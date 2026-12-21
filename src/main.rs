#![windows_subsystem = "windows"]
//! Автокликер для Windows — окно в стиле «матовое стекло» (фиолет + малина).
//! Rust + чистый Win32/GDI: без браузера, без рантаймов, один маленький exe.
//! Большое окно с боковыми вкладками: «Кликер», «Зум», «Где», «Графика», «FPS».

mod boost;
mod clicker;
mod macrorec;
mod filter;
mod game;
mod gfx;
mod indicator;
mod keys;
mod keyclick;
mod net;
mod rbxinfo;
mod ai;
mod rbxset;
mod rbxtex;
mod rbxui;
mod rec;
mod clipedit;
mod montage;
mod music;
mod ffmpeg;
mod voice;
mod web;
mod github;
mod webview2;
mod overlay;
mod player;
mod settings;
mod icons;
mod share;
mod space;
mod disk;
mod sysinfo;
mod update;
mod preview;
mod thumbs;
mod fpsmeter;
mod xhair;
mod zoom;
mod ask;
mod security;
mod weapons;
mod assistant;
mod killwatch;

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, AtomicU8, Ordering::Relaxed};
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

use clicker::{SHARED, TRIGGER_HOLD, TRIGGER_LMB, TRIGGER_TOGGLE, WM_APP_PICKED, WM_APP_RMB, WM_APP_STATE, WM_APP_WEAPONS};
use update::WM_APP_UPDATE;
use gfx::*;

pub const MAX_INTERVAL: u32 = 600_000;
const VERSION: &str = env!("CARGO_PKG_VERSION");
const CLASS: &str = "AutoClickerPaperWindow";

// логические размеры окна (при 100% масштабе). Окно можно растягивать и разворачивать.
const W0: i32 = 980;
const H0: i32 = 660;
const MIN_W: i32 = 940;
const MIN_H: i32 = 650;
const M: i32 = 22;
/// верхняя полоса (своя, вместо заголовка Windows): игра, тема, ВКЛ/ВЫКЛ, кнопки окна
const HEADER: i32 = 40;
/// содержимое ниже шапки поднято на столько (раньше шапка была 74 + заголовок Windows)
const SHIFT: i32 = 40;
/// ширина кнопки окна (свернуть / развернуть / закрыть)
const WBTN_W: i32 = 46;
/// ширина боковой панели с вкладками
const SB: i32 = 236;
/// ширина свёрнутой боковой панели (только значки)
const SB_C: i32 = 64;
/// левый край содержимого вкладки
const CX: i32 = SB + 26;
const TAB_Y: i32 = 90;
const TAB_H: i32 = 33;
const TAB_GAP: i32 = 2;
const WIN_STYLE: WINDOW_STYLE = WS_OVERLAPPEDWINDOW;

const ID_EDIT: usize = 100;
const ID_AI_EDIT: usize = 101;
const ID_AI_KEY: usize = 102;
/// поля «мс» на странице «Клики на клавишах»: 110..=115
const ID_KB0: usize = 110;
const TIMER_UI: usize = 1;
const TIMER_CAPTURE: usize = 2;
const TIMER_ZOOM: usize = 3;
const WM_APP_RESTARTED: u32 = 0x8000 + 20;
const WM_APP_TEX: u32 = 0x8000 + 23;
const WM_APP_UI: u32 = 0x8000 + 24;
/// проверка «Безопасности» закончилась (wparam: 1 — Защитник Windows)
const WM_APP_SCAN: u32 = 0x8000 + 26;

// кликабельные элементы
const TAB0: u32 = 1; // 1..=9 (вкладки слева; страница Roblox открывается из карточки)
const CHIP0: u32 = 10; // 10..=15
const KEYBOX: u32 = 20;
const TRIG0: u32 = 30; // 30..=32
const BTN0: u32 = 40; // 40..=42
const ACT0: u32 = 50; // 50..=51
const IND: u32 = 60;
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
const MONCT: u32 = 149; // «Текст чётче (ClearType)» — переключатель в «Цвета экрана»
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
const BTRIM: u32 = 1005; // «Освобождать память сразу»
const BVFX: u32 = 1006; // визуальные эффекты Windows — «наилучшая производительность»
const MEMNOW: u32 = 1007; // кнопка «Освободить память сейчас»
const BMIN: u32 = 233;
const BGPU: u32 = 234;
const BDVR: u32 = 235;
const BWHITE: u32 = 236;
const BFPS: u32 = 237;
const BGM: u32 = 238;
const UNDO: u32 = 239;
/// «Замерить FPS»
const FPS_TEST: u32 = 460;
// вкладка «Кликер» → страница «Клики на клавишах»
const KB_VIEW: u32 = 470;
const KB_BACK: u32 = 471;
const KB_ON: u32 = 472;
const KB_ADD: u32 = 473;
const KB_KEY0: u32 = 474; // 474..=479 — сменить клавишу
const KB_BTN0: u32 = 480; // 480..=497 — кнопка мыши (ряд*3 + 0 левая / 1 правая / 2 средняя)
const KB_DEL0: u32 = 500; // 500..=505 — убрать
const KB_TRIG0: u32 = 510; // 510 — нет, 511 — ПКМ, 512 — своя кнопка (общий запуск всех клавиш)
const KB_GRP0: u32 = 515; // 515 — все разом, 516 — по очереди
/// страница «AFK / экран не гаснет» (автокликера)
const AFK_DELAY0: u32 = 520; // 520..=525 — «начать через»
const AFK_SCREEN: u32 = 526; // «экран не гаснет»
const AFK_VIEW: u32 = 527; // карточка на вкладке «Кликер» → страница AFK
const AFK_DELAYS: [u32; 6] = [0, 5, 10, 30, 60, 300];
/// страница «Запись мыши»
const MAC_VIEW: u32 = 560;
const MAC_REC: u32 = 561;
const MAC_PLAY: u32 = 562;
const MAC_CLR: u32 = 563;
const AFK_TOGGLE: u32 = 564; // страница AFK: в один клик «Вкл / выкл» (свободен: 560..=569 зарезервированы под эти страницы)
/// кнопки ряда → действие: «Клавиша» (повтор), ЛКМ, ПКМ
const KB_ACTS: [u8; 3] = [keyclick::KEY, 0, 1];
const KB_DEL_END: u32 = KB_DEL0 + keyclick::MAX as u32 - 1;
const KB_KEY_END: u32 = KB_KEY0 + keyclick::MAX as u32 - 1;
const KB_BTN_END: u32 = KB_BTN0 + 3 * keyclick::MAX as u32 - 1;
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
const AI_COPY: u32 = 558; // «Копировать код» в чате (только когда ИИ прислал код)
const AI_FULL: u32 = 559; // чат ИИ на весь экран / свернуть
const AI_OPENB: u32 = 566; // «Открыть в браузере» — предпросмотр кода (HTML/CSS/JS)
const AI_PCOPY: u32 = 568; // «Копировать» в шапке превью
const AI_GHPASTE: u32 = 569; // «Вставить токен» GitHub на странице «Ключ и модель»
const AI_GHCLEAR: u32 = 570; // «Убрать» токен GitHub
const AI_SPLIT: u32 = 567; // разделитель «чат | превью» в полноэкранном режиме
const AI_CLEAR: u32 = 288;
const AI_MIC: u32 = 289;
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
const TEXTRY: u32 = 333;
const UIOPEN: u32 = 334;
const UIFONT0: u32 = 360; // 360..=367 — шрифт (0 — родной, 7 — свой файл)
const UITINT0: u32 = 370; // 370..=377 — цвет значков (0 — родной)
const UITR0: u32 = 380; // 380..=383 — фон меню Roblox
const UITS0: u32 = 384; // 384..=387 — размер текста меню Roblox
const UISKY: u32 = 388;
const UICUR: u32 = 389;
const UITHEME: u32 = 390;
const UIAUTORS: u32 = 391;
/// кнопки окна в своей шапке
const WBTN0: u32 = 395;
const WMAXB: u32 = 396;
const WCLOSEB: u32 = 397;
/// вкладка «Запись»
const REC_GO: u32 = 400;
const REC_SHOT: u32 = 401;
const REC_CUR: u32 = 402;
const REC_CROP: u32 = 403;
const REC_AUDIO: u32 = 404;
const REC_FPS0: u32 = 405; // 405..=406 — 30 / 60
const REC_Q0: u32 = 407; // 407..=409 — обычное / высокое / максимум
const REC_FOLDER: u32 = 410;
const REC_FILE0: u32 = 411; // 411..=416 — последние записи
const ED_BACK: u32 = 420;
const ED_BAR: u32 = 421;
const ED_A: u32 = 422;
const ED_B: u32 = 423;
const ED_KEEP: u32 = 424;
const ED_CUT: u32 = 425;
const ED_SAVE: u32 = 426;
const ED_PLAY: u32 = 427;
const REC_SEL0: u32 = 440; // 440..=445 — галочки «в склейку»
const REC_JOIN: u32 = 446;
const REC_HK0: u32 = 447; // 447..=448 — сменить клавишу записи / скриншота
const REC_OVL: u32 = 449;
const REC_WM: u32 = 452; // «Водяной знак игры» в настройках записи
/// «Скрывать интерфейс Roblox при записи» (Shift+F6) — настройка записи
const REC_HUD: u32 = 749;
const REC_XHIDE: u32 = 750; // «Прятать прицел при записи» в настройках записи
const REC_CLEAN: u32 = 1004; // «Чистый кадр» — урезать края с HUD
const ASST_SHOT: u32 = 1003; // прятать помощника во время скриншота
const ASST_EN: u32 = 980; // «Помощник в углу игры» — включён/выключен
const ASST_SZ0: u32 = 981; // 981..983 — размер С/М/Б
const ASST_COR0: u32 = 984; // 984..987 — угол (↗ ↖ ↘ ↙)
const ASST_HIDE: u32 = 988; // прятать помощника при записи и скриншоте
const ASST_SKIN: u32 = 991; // показывать свой скин из Roblox (один в один)
const REC_MIC: u32 = 992; // писать голос с микрофона (ты + игра)
const ASST_BUBBLE: u32 = 994; // облачко с мыслями/ответами ИИ над головой
const ASST_FX: u32 = 995; // искры, ноты, конфетти (выключи — меньше движения)
const ASST_KILL: u32 = 996; // ИИ следит за лентой убийств и хвалит
const ASST_A0: u32 = 997; // 997..1000 — прозрачность окна помощника (100/85/70/50%)
const ASST_SAY: u32 = 1001; // «Скажи что-нибудь» — проверить облачко
const ASST_KRESET: u32 = 1002; // сбросить счётчик замеченных убийств
const GFXALL: u32 = 989; // развернуть/свернуть все галочки «Графики»
const GFXSMART: u32 = 990; // переход на «Умный подбор» из свёрнутых галочек
/// «✨ ИИ-монтаж» в списке записей и в редакторе
const REC_AIMT: u32 = 450;
const ED_AIMT: u32 = 428;
/// «Показать в папке» в редакторе
const ED_DIR: u32 = 429;
/// 451..=456 — «папка» на карточке записи: открыть Проводник с выделенным файлом
const REC_DIR0: u32 = 451;
/// на время записи/скриншота прячем свои оверлеи (кружок, прицел, круг) — окно и так их не захватывает (WGC), но так чище
static CAPTURE_HIDE: AtomicBool = AtomicBool::new(false);
/// что именно захватываем: 0 — нет, 1 — запись, 2 — скриншот (чтобы помощник-«питомец» мог остаться на месте)
static CAPTURE_HIDE_KIND: AtomicU8 = AtomicU8::new(0);

/// сколько последних записей показывать
const REC_NMAX: usize = 6;
/// сколько записей держать в памяти списка (листается колесом мыши; все файлы всегда в «Видео\AutoClicker»)
const REC_MAX: usize = 120;
/// плавное появление окна и экран загрузки
const TIMER_FADE: usize = 4;
/// плавная смена масштаба окна
const TIMER_SCALE: usize = 7;
const TIMER_PGF: usize = 8;
const TIMER_SPACE: usize = 9;
const TIMER_ASST: usize = 10;
const SPLASH_MS: f32 = 800.0;
const FADE_MS: f32 = 360.0;
/// горячие клавиши записи (RegisterHotKey)
const HK_REC: i32 = 1;
const HK_SHOT: i32 = 2;
/// «Сохранить повтор» (последние N секунд)
const HK_REPLAY: i32 = 3;
/// «Повтор» (как «Клип» в Medal): вкл, длина 15 с / 30 с / 1 мин / 2 мин, клавиша, сохранить
const REC_RPL_ON: u32 = 640;
const REC_RPL_LEN0: u32 = 641; // 641..=644
const REC_RPL_HK: u32 = 645;
const REC_RPL_SAVE: u32 = 646;
const RPL_LENS: [u32; 4] = [15, 30, 60, 120];
/// 650..=655 — «↗ Поделиться» на карточке записи
const REC_SHARE0: u32 = 650; // 650..=655
/// страница «Поделиться»: назад и цели (YouTube, TikTok, Medal, Discord/Telegram, 9:16, папка)
const SH_BACK: u32 = 660;
const SH_T0: u32 = 661; // 661..=666
/// «Настройки» в шапке и страница настроек (какие разделы показывать в меню, тема)
const SETBTN: u32 = 670;
const SET_TAB0: u32 = 671; // 671..=681 — разделы 1..11
const SET_ALL: u32 = 684;
const SET_BACK: u32 = 685;
/// «Обновить» — оранжевая стрелка на «Настройки» и строка на странице «Настройки»
const SET_UPDATE: u32 = 565;
const SET_THEME0: u32 = 686; // 686..=687 — светлая / тёмная
const RMOTION: u32 = 214;
const RWINOPT: u32 = 215;
const RFSO: u32 = 216;
const RMOUSE: u32 = 217;
// ещё галочки «Графики» (2.20): настройки самого Roblox и Windows, которые реально работают
const RFULL: u32 = 530;
const RANIM: u32 = 531;
const RSTATS: u32 = 532;
const RBADGE: u32 = 533;
const RPLIST: u32 = 534;
const RCHAT: u32 = 535;
const RSTICKY: u32 = 536;
const RWINKEY: u32 = 537;
/// цвет солнца / луны: 540 — как в узоре, 541..=548 — rbxtex::BODY_COLORS
const TEXCOL0: u32 = 540;
const TEXCOL_END: u32 = TEXCOL0 + 8;
/// Crossroads — классическая карта Roblox: стандартное небо, пластик с шипами, стандартные звуки.
const TEST_PLACE: &str = "roblox://experiences/start?placeId=1818";
const SND0: u32 = 600; // 600..=631 — звук (ряд*4 + вариант: родной / тишина / [Oof!] / свой файл)
const SND_ROWS: usize = 8;
const SND_END: u32 = SND0 + (SND_ROWS * 4) as u32 - 1;

const TAB_CLICKER: u8 = 0;
const TAB_ZOOM: u8 = 1;
const TAB_WHERE: u8 = 2;
const TAB_GFX: u8 = 3;
const TAB_BOOST: u8 = 4;
const TAB_XHAIR: u8 = 5;
const TAB_SMART: u8 = 6;
const TAB_AI: u8 = 7;
/// запись игры, скриншоты, редактор
const TAB_REC: u8 = 8;
/// страница профиля, игры и сервера Roblox (открывается из карточки слева)
const TAB_RBX: u8 = 15;
/// страница «Настройки» (из шапки)
const TAB_SET: u8 = 14;
/// «Место на диске»: очистка мусора и перенос папок на другой диск
const TAB_DISK: u8 = 9;
/// id кнопки этой вкладки (1..=9 — первые девять; 10 занят чипами интервала)
const TAB_DISK_ID: u32 = 459;
/// колесо мыши переключает оружие (Roblox и др.: клавиши 1–9), круг слева внизу экрана
const TAB_WPN: u8 = 10;
/// вирусы и майнеры, удаление программ
const TAB_SEC: u8 = 11;
const TAB_ASST: u8 = 12;
/// вкладка «Место на диске»
const DSK_CLEAN: u32 = 700;
const DSK_CAT0: u32 = 701; // 701..=710 — пункты очистки
const DSK_OPEN0: u32 = 711; // 711..=718 — «Открыть» у большой папки
const DSK_MOVE0: u32 = 720; // 720..=727 — «Перенести на D:»
const DSK_APPS: u32 = 729;
const DSK_DRV0: u32 = 730; // 730..=733 — карточки дисков
/// «Настройки записи» (отдельная страница, чтобы на главной было только нужное)
const REC_SETS: u32 = 740;
const REC_SET_BACK: u32 = 741;
/// «💧 Знак: вкл/выкл» — быстрая кнопка водяного знака на главной «Записи»
const REC_WM_Q: u32 = 746;
const REC_DRV0: u32 = 742; // 742..=744 — куда сохранять: диск
const REC_RESET: u32 = 745; // «Вернуть как было» — отменить случайный выбор диска
/// новые вкладки (2.23) и шапка
const TAB_WPN_ID: u32 = 755; // 750 освобождено для REC_XHIDE (раньше была коллизия)
const TAB_SEC_ID: u32 = 751;
const TAB_ASST_ID: u32 = 754;
/// штамп ВКЛ/ВЫКЛ в шапке — теперь это и кнопка (большой «ВКЛЮЧИТЬ» убран)
const STAMP: u32 = 752;
/// круглая кнопка «‹ / ›» — свернуть / развернуть боковую панель
const SIDETAB: u32 = 753;
/// вкладка «Оружие»
const WG_EN: u32 = 760;
const WG_GAME: u32 = 761;
const WG_MINUS: u32 = 762;
const WG_PLUS: u32 = 763;
const WG_SWALLOW: u32 = 764;
const WG_HUD: u32 = 765;
const WG_SLOT0: u32 = 770; // 770..=778 — ячейка: сменить оружие
const WG_SLOT_END: u32 = 778;
/// вкладка «Безопасность»
const SEC_VIEW0: u32 = 780; // 780..=781 — «Проверка» / «Программы»
const SEC_SCAN: u32 = 782;
const SEC_DELALL: u32 = 783;
const SEC_RESTORE: u32 = 784;
const SEC_PURGE: u32 = 785;
const SEC_DEFENDER: u32 = 786;
const SEC_DEL0: u32 = 790; // 790..=795 — «В карантин» / «Исправить» у строки
const SEC_DEL_END: u32 = 795;
const SEC_UP: u32 = 798;
const SEC_DOWN: u32 = 799;
const SEC_REFRESH: u32 = 800;
const SEC_UNINSTALL: u32 = 801;
const SEC_AI: u32 = 802; // «🤖 Спросить ИИ про находки»
const SEC_APP0: u32 = 810; // 810..=817 — строки списка программ
const SEC_APP_END: u32 = 817;
const SEC_ROWS: usize = 6;
const APP_ROWS: usize = 8;
/// имена разделов для ИИ ([[hide:fps]]) — по порядку вкладок 1..8
const TAB_KEYS: [&str; 12] = ["zoom", "where", "gfx", "fps", "xhair", "smart", "ai", "rec", "disk", "weapons", "security", "assistant"];
const TAB_NAMES: [(&str, &str); 13] = [
    ("Кликер", "интервал, кнопка, режим"),
    ("Зум", "приближение на ПКМ"),
    ("Где", "только в игре, индикатор"),
    ("Графика", "цвета экрана, Roblox"),
    ("FPS", "ускорение, рестарт Roblox"),
    ("Прицел", "свой прицел, картинка"),
    ("Умный подбор", "анализ ПК, авто-FPS"),
    ("ИИ-помощник", "настоящий ИИ, советы"),
    ("Запись", "видео, скриншоты, обрезка"),
    ("Место на диске", "очистка, перенос на D:"),
    ("Оружие", "колесо мыши, круг на экране"),
    ("Безопасность", "вирусы, майнеры, программы"),
    ("Помощник", "живой помощник в углу игры"),
];
const AI_QUESTIONS: [(&str, &str); 3] = [
    ("Проанализируй мой ПК", "Проанализируй мой компьютер и текущую нагрузку. Что мешает FPS и что включить?"),
    ("Как поднять FPS?", "Как мне поднять FPS в Roblox прямо сейчас? Включи, что нужно."),
    ("Нарисуй прицел", "Нарисуй мне красивый яркий прицел-картинку (на прозрачном или тёмном фоне) и поставь его."),
];

/// Результат перезапуска Roblox из фонового потока.
static RESTART_MSG: Mutex<String> = Mutex::new(String::new());
/// результат замены текстуры из фонового потока: (материал, источник, итог)
static TEX_DONE: Mutex<Option<(String, String, Result<usize, String>)>> = Mutex::new(None);
/// что нашлось в установленном Roblox: (картинки, звуки, как выглядят родные текстуры)
type TexScan = (Vec<&'static str>, Vec<&'static str>, Vec<(&'static str, Img)>);
static TEX_SCAN: Mutex<Option<TexScan>> = Mutex::new(None);
/// графика в настройках самого Roblox (0 — авто/не знаю)
static TEX_Q: AtomicU32 = AtomicU32::new(0);
/// результат перекраски значков Roblox из фонового потока: (цвет, итог)
static UI_DONE: Mutex<Option<(String, Result<usize, String>)>> = Mutex::new(None);
/// «Безопасность»: итог фоновой проверки и проверки Защитником (забирает окно по WM_APP_SCAN)
static SCAN_RES: Mutex<Option<Vec<security::Threat>>> = Mutex::new(None);
static DEFENDER_RES: Mutex<Option<Result<bool, String>>> = Mutex::new(None);
/// итог исправления с правами администратора: ((что, где), код PowerShell или ошибка)
static FIX_RES: Mutex<Option<((String, String), Result<u32, String>)>> = Mutex::new(None);

const CHIPS: [u32; 6] = [1, 10, 50, 100, 500, 1000];
const BOOST_IDS: [u32; 11] = [BPRIO, BBG, BPOWER, BGPU, BDVR, BFPS, BGM, BWHITE, BMIN, BTRIM, BVFX];
/// галочки на «Графике» (по две в ряд)
const GFX_CHECKS: [u32; 18] = [
    RGRASS, RSKY, RLOD, RLIGHT, RDPI, RMOTION, RFS, RFSO, RFULL, RWINOPT, RANIM, RMOUSE, RSTATS, RBADGE, RPLIST, RCHAT,
    RSTICKY, RWINKEY,
];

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
    icon: HFONT,
    code: HFONT,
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
            // значки Windows (микрофон, отправить, стоп) — гладкие, как текст
            icon: font(p(17.0), FW_NORMAL as i32, false, "Segoe MDL2 Assets"),
            code: font(p(12.0), FW_NORMAL as i32, false, "Consolas"),
        }
    }
    unsafe fn delete(&self) {
        for f in [
            self.title, self.sub, self.label, self.body, self.body_b, self.small, self.key, self.num, self.big,
            self.stamp, self.icon,
        ] {
            DeleteObject(f);
        }
    }
}

/// Сторож просадок FPS: тихо считает кадры игры, пока она на экране; FPS упал — сам включает ускорение.
struct FpsWatch {
    meter: fpsmeter::Meter,
    hwnd: isize,
    last_frames: u64,
    last: std::time::Instant,
    /// обычный FPS этой игры (плавное среднее, просадки в него не попадают)
    base: f32,
    samples: u32,
    low: u8,
    fps: f32,
}

/// Замер FPS: 0 — разгон без ускорения, 1 — замер без ускорения, 2 — разгон с ускорением, 3 — замер с ним.
struct FpsTest {
    meter: fpsmeter::Meter,
    hwnd: isize,
    phase: u8,
    /// сколько секунд текущей стадии игра была на переднем плане
    acc: f32,
    frames: u64,
    last_frames: u64,
    last: std::time::Instant,
    started: std::time::Instant,
    /// FPS без ускорения
    without: f32,
}

/// Хэш текста сообщения — чтобы свёрнутость кодовых «файлов» не плыла при новых сообщениях.
fn msg_hash(text: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut h);
    h.finish()
}

/// Вырезать подстроку между a и b (для <title>).
fn between<'a>(s: &'a str, a: &str, b: &str) -> Option<&'a str> {
    let i = s.find(a)? + a.len();
    let j = s[i..].find(b)? + i;
    Some(&s[i..j])
}

/// Кнопки «файлов» в чате: развернуть/свернуть блок кода и скопировать его.
#[derive(Clone)]
struct CodeHit {
    id: u32,
    mkey: u64,
    run: usize,
    rect: RECT,
    body: String,
}

const AI_CODETGL0: u32 = 900; // 900..=939 — развернуть/свернуть блок кода (в 600.. сидят ЗВУКИ)
const AI_CODECOPY0: u32 = 940; // 940..=979 — скопировать блок кода

struct App {
    hwnd: HWND,
    edit: HWND,
    scale: f32,
    fonts: Fonts,
    edit_brush: HBRUSH,
    texture: Vec<u32>,
    tex_size: (i32, i32),
    bg_space: bool,
    space_fx: space::Space,
    /// буфер кадра окна (DIB) — один на всё время, пересоздаётся только при смене размера
    back_bmp: HBITMAP,
    back_bits: *mut core::ffi::c_void,
    back_size: (i32, i32),
    /// окно двигают/тянут мышкой (модальный цикл Windows): двигают — не перерисовываем вовсе
    sizemove: Cell<bool>,
    sized: Cell<bool>,
    deferred: Cell<bool>,
    /// плавная смена масштаба (развернул окно): (с какого, до какого, когда начали)
    scale_anim: Option<(f32, f32, std::time::Instant)>,
    /// перетекание на новую страницу (с пустого холодного фона)
    page_fade: Option<std::time::Instant>,
    /// какая страница нарисована в кадре
    last_tab: u8,
    dpi_seen: f32,
    /// раскладка чата ИИ (высоты сообщений) — пересчитывается только когда чат или ширина поменялись
    ai_layout: RefCell<(u64, Vec<(i32, i32)>, i32)>,
    /// свёрнутость кодовых «файлов» в чате (сообщение, номер кодового блока)
    ai_code_open: std::cell::RefCell<std::collections::HashSet<(u64, usize)>>,
    ai_code_stamp: Cell<u64>,
    /// прямоугольники кнопок файлов — пересобираются при каждой отрисовке чата
    code_hits: RefCell<Vec<CodeHit>>,
    /// логический размер клиентской области
    lw: i32,
    lh: i32,
    hover: u32,
    tracking: bool,
    capturing: bool,
    picking: bool,
    cap_prev: [bool; 256],
    tab: u8,
    /// вкладка «Запись»: 0 — запись и список, 1 — редактор
    rec_view: u8,
    /// «Место на диске»: что чистить, итог, «Точно?» у переноса, последний виденный результат замера
    dsk_sel: [bool; 10],
    dsk_msg: String,
    dsk_confirm: Option<PathBuf>,
    dsk_gen: u64,
    rec_msg: String,
    /// что последним ушло в водяной знак на видео (ключ «игра|иконка»)
    wm_game: Option<String>,
    rec_files: Vec<std::path::PathBuf>,
    /// «Запись»: сколько строк списка пролистано вниз (колесо мыши)
    rec_scroll: usize,
    /// идёт замер FPS (без ускорения → с ускорением)
    fps_test: Option<FpsTest>,
    fps_watch: Option<FpsWatch>,
    /// до какого момента держим ускорение после просадки FPS
    fps_hot_until: Option<std::time::Instant>,
    /// не вышло начать подсчёт кадров — не пробуем до этого тика
    fps_watch_retry: u32,
    /// сколько раз сторож ловил просадку за игру
    fps_drops: u32,
    /// горячие клавиши F7/F8 заняты другой программой
    rec_hk_fail: bool,
    /// записи, отмеченные для склейки (по порядку отметки)
    rec_sel: Vec<std::path::PathBuf>,
    rec_joining: bool,
    /// записи, выбранные для ИИ-монтажа (ждём идею в чате)
    mt_files: Vec<std::path::PathBuf>,
    /// окно, которое пишем / снимаем (для рамки и всплывашки)
    rec_win: isize,
    /// hwnd игры, у которой мы шлёпнули Shift+F6 (интерфейс Roblox спрятан) — вернём после записи
    cap_hud: isize,
    /// что ждёт нажатия клавиши: 0 — клавиша кликера, 1 — запись, 2 — скриншот, 3 — повтор
    cap_target: u8,
    /// клавиша «Сохранить повтор» занята другой программой
    rpl_hk_fail: bool,
    /// страница «Поделиться»: какой файл и что получилось
    sh_path: Option<std::path::PathBuf>,
    sh_msg: String,
    /// откуда открыли «Настройки» (туда и вернуться)
    set_prev: u8,
    /// когда окно показалось (экран загрузки) и снимок экрана загрузки для плавного перехода
    boot: std::time::Instant,
    splash: Vec<u32>,
    ed_path: Option<std::path::PathBuf>,
    /// длительность, позиция, начало и конец выделения — в 100-нс тиках
    ed_dur: i64,
    ed_pos: i64,
    ed_a: i64,
    ed_b: i64,
    /// true — вырезать выделенное, false — оставить только его
    ed_cut: bool,
    ed_img: Option<Img>,
    ed_busy: bool,
    ed_drag: bool,
    /// что тянем на шкале: 0 — перемотка, 1 — левая ручка, 2 — правая
    ed_grab: u8,
    /// когда последний раз перерисовывали окно целиком во время просмотра
    ed_full: std::time::Instant,
    ed_msg: String,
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
    /// «Обновить?» ждём второго нажатия (до какого тика)
    upd_armed: u32,
    /// кнопка, зажатая прямо сейчас (id) — «эффект нажатия»; 0 — нет
    pressed: u32,
    /// чат ИИ на весь экран (боковая панель скрыта)
    ai_full: bool,
    /// доля ширины, занятая превью справа в чистом полноэкранном режиме (0.3..0.7)
    ai_split: f32,
    /// тянем разделитель «чат | превью»
    ai_split_drag: bool,
    /// прокрутка кода в превью (в строках)
    ai_code_scroll: i32,
    ai_code_max: Cell<i32>,
    /// когда сам перезапустить Roblox после смены его файлов (тик таймера; 0 — не надо)
    auto_rs: u32,
    restart_msg: String,
    /// до какого тика показывать restart_msg
    msg_until: u32,
    ticks: u32,
    hand: HCURSOR,
    arrow: HCURSOR,
    sizewe: HCURSOR,
    /// профиль Roblox и текущая игра (из логов + roblox.com)
    rbx: rbxinfo::Info,
    /// аватарка и иконка игры, уже под размер экрана
    avatar_px: Option<Img>,
    icon_px: Option<Img>,
    /// свечения, собранные во время рисования: (прямоугольник, радиус, цвет, сила)
    glows: RefCell<Vec<(RECT, i32, u32, f32)>>,
    /// иконки, которые нужно наложить на пиксельную фазу (x, y, имя, «выбрано», размер)
    icon_reqs: std::cell::RefCell<Vec<(i32, i32, &'static str, bool, i32)>>,
    /// картинки-превью из ответов ИИ: (url, x, y, w, h) — рисуются в draw_images
    chat_imgs: std::cell::RefCell<Vec<(String, i32, i32, i32, i32)>>,
    /// живой помощник в правом верхнем углу (аватар Roblox)
    assistant: assistant::Assistant,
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
    /// открытый Roblox запущен раньше, чем записаны наши файлы (он их ещё не видит)
    tex_stale: bool,
    /// страница «Оформление Roblox»: сообщения, идёт ли перекраска, шрифты для предпросмотра
    ui_msg: String,
    tint_msg: String,
    gbs_msg: String,
    ui_busy: bool,
    ui_fonts: Vec<HFONT>,
    /// вкладка «Кликер»: 0 — главная, 1 — «Клики на клавишах»
    click_view: u8,
    /// AFK: АФК-задержка старта; следим за running, чтобы взвести паузу и «экран не гаснет»
    afk_run_seen: bool,
    /// клики на клавишах: список, поля «мс», сообщение, что показано (для перерисовки)
    kb: Vec<keyclick::Bind>,
    kb_edits: [HWND; keyclick::MAX],
    kb_msg: String,
    kb_seen: (u32, u64),
    /// боковая панель свёрнута в значки
    side_compact: bool,
    /// круг оружия слева внизу экрана (прозрачное окно поверх игры)
    hud: weapons::Hud,
    /// готовые картинки: значки оружия и круг-превью (рисовать их дорого)
    wg_icons: RefCell<Vec<((u8, bool, i32), Img)>>,
    wg_prev: RefCell<Option<((u8, u8, [u8; 9], i32), Img)>>,
    /// предпросмотр помощника: ключ — (w, h, len px) исходного скина
    asst_prev: RefCell<Option<((i32, i32, usize), Img)>>,
    /// последний ответ ИИ, показанный облачком над помощником (чтобы не повторять)
    ai_bubble_seen: String,
    /// «Безопасность»: 0 — проверка, 1 — программы; находки, сообщения, список программ
    sec_view: u8,
    sec_threats: Vec<security::Threat>,
    sec_scanning: bool,
    sec_scanned: bool,
    sec_stats: Vec<String>,
    sec_elapsed: u64,
    sec_defender: bool,
    sec_msg: String,
    sec_apps: Vec<security::InstalledApp>,
    sec_apps_loaded: bool,
    sec_apps_scroll: usize,
    sec_apps_sel: usize,
    sec_quarantine_n: usize,
}

static APP: AtomicPtr<App> = AtomicPtr::new(null_mut());
static WEBVIEW2_NOTE: AtomicBool = AtomicBool::new(false);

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

/// ---- Подсветка синтаксиса для превью кода (простая, без сети и библиотек) ----
#[derive(Clone, Copy, PartialEq)]
enum Tok { Kw, Str, Com, Num, Plain }
fn tok_color(t: Tok) -> u32 {
    match t {
        Tok::Kw => rgb(243, 196, 106),   // янтарные ключевые слова
        Tok::Str => rgb(163, 211, 156),  // мягкий зелёный — строки
        Tok::Com => rgb(140, 134, 124),  // тёплый серый — комментарии
        Tok::Num => rgb(127, 184, 240),  // мягкий синий — числа
        Tok::Plain => rgb(238, 229, 212),
    }
}
fn kws_for(lang: &str) -> &'static [&'static str] {
    const RUST: &[&str] = &["fn","let","mut","pub","struct","enum","impl","trait","for","in","while","if","else","match","return","use","mod","crate","where","async","await","move","ref","self","Self","const","static","unsafe","dyn","loop","break","continue","type","as","Box","Vec","Option","Result"];
    const LUA: &[&str] = &["local","function","end","then","else","elseif","if","for","while","do","return","in","not","and","or","nil","true","false","break","continue","require","local"];
    const PY: &[&str] = &["def","return","if","elif","else","for","while","in","not","and","or","import","from","as","with","lambda","pass","break","continue","class","try","except","finally","raise","None","True","False","async","await","yield","is","print","self"];
    const JS: &[&str] = &["function","const","let","var","return","if","else","for","while","do","switch","case","break","continue","new","typeof","instanceof","in","of","class","extends","super","import","from","export","default","async","await","try","catch","finally","throw","this","null","undefined","true","false","yield","static","get","set"];
    const JAVA: &[&str] = &["public","private","protected","class","interface","enum","extends","implements","static","final","void","int","long","double","float","boolean","char","byte","short","if","else","for","while","do","switch","case","break","continue","return","new","try","catch","finally","throw","throws","import","package","this","super","null","true","false"];
    const CPP: &[&str] = &["include","define","int","void","float","double","char","bool","if","else","for","while","do","switch","case","break","continue","return","struct","class","namespace","using","template","const","static","auto","new","delete","try","catch","throw","nullptr","true","false"];
    const SH: &[&str] = &["if","then","else","fi","for","while","do","done","function","return","in","echo","local","exit"];
    const SQL: &[&str] = &["SELECT","FROM","WHERE","INSERT","UPDATE","DELETE","JOIN","ON","GROUP","ORDER","BY","LIMIT","CREATE","TABLE","VALUES","SET","INTO","AS","AND","OR","NOT","NULL"];
    match lang {
        "rust" | "rs" => RUST,
        "lua" | "luau" | "roblox" => LUA,
        "python" | "py" => PY,
        "js" | "javascript" | "mjs" | "ts" | "typescript" | "jsx" | "tsx" => JS,
        "java" => JAVA,
        "cpp" | "c" | "cc" | "h" | "hpp" | "c++" => CPP,
        "sh" | "bash" | "shell" | "ps1" | "powershell" => SH,
        "sql" => SQL,
        _ => &[],
    }
}
fn hl(line: &str, kws: &[&str]) -> Vec<(String, Tok)> {
    let ch: Vec<char> = line.chars().collect();
    let mut out: Vec<(String, Tok)> = Vec::new();
    let t = line.trim_start();
    if t.starts_with("//") || t.starts_with("--") || t.starts_with('#') {
        return vec![(line.to_string(), Tok::Com)];
    }
    let mut i = 0usize;
    while i < ch.len() {
        let c = ch[i];
        if c == '"' || c == '\'' || c == '`' {
            let q = c;
            let start = i;
            i += 1;
            while i < ch.len() {
                if ch[i] == '\\' {
                    i = (i + 2).min(ch.len());
                    continue;
                }
                if ch[i] == q {
                    i += 1;
                    break;
                }
                i += 1;
            }
            out.push((ch[start..i].iter().collect(), Tok::Str));
        } else if c == '/' && i + 1 < ch.len() && ch[i + 1] == '*' {
            let start = i;
            i += 2;
            while i + 1 < ch.len() && !(ch[i] == '*' && ch[i + 1] == '/') {
                i += 1;
            }
            i = (i + 2).min(ch.len());
            out.push((ch[start..i].iter().collect(), Tok::Com));
        } else if c.is_ascii_digit() {
            let start = i;
            while i < ch.len() && (ch[i].is_ascii_alphanumeric() || ch[i] == '.' || ch[i] == '_') {
                i += 1;
            }
            out.push((ch[start..i].iter().collect(), Tok::Num));
        } else if c == '_' || c.is_alphabetic() {
            let start = i;
            while i < ch.len() && (ch[i] == '_' || ch[i].is_alphanumeric()) {
                i += 1;
            }
            let w: String = ch[start..i].iter().collect();
            let t = if kws.iter().any(|k| *k == w) { Tok::Kw } else { Tok::Plain };
            out.push((w, t));
        } else {
            let start = i;
            i += 1;
            while i < ch.len() && !(ch[i] == '"' || ch[i] == '\'' || ch[i] == '`' || ch[i] == '_' || ch[i].is_alphanumeric()) {
                i += 1;
            }
            out.push((ch[start..i].iter().collect(), Tok::Plain));
        }
    }
    out
}

/// вставили в чат токен GitHub? (ghp_…, github_pat_… …)
fn looks_github_token(q: &str) -> bool {
    let q = q.trim();
    (q.starts_with("ghp_") || q.starts_with("github_pat_") || q.starts_with("gho_") || q.starts_with("ghu_") || q.starts_with("ghs_") || q.starts_with("ghr_")) && q.len() >= 20
}

/// Плитка кода: всегда тёмный тёплый графит (как редактор), и в тёмной, и в светлой теме.
#[inline]
fn code_bg() -> u32 { rgb(34, 30, 27) }
#[inline]
fn code_line() -> u32 { rgb(84, 72, 60) }
#[inline]
fn code_fg() -> u32 { rgb(238, 229, 212) }
#[inline]
fn code_lang() -> u32 { rgb(243, 196, 106) }
/// акценты чистого полноэкранного ИИ: синие (остальная программа — янтарная)
#[inline]
fn ai_accent() -> u32 { rgb(93, 141, 240) }
#[inline]
fn ai_accent_soft() -> u32 { rgb(150, 186, 250) }

#[inline]
fn push_run(out: &mut Vec<(bool, String, String)>, code: bool, text: &str) {
    if text.is_empty() {
        return;
    }
    out.push((code, text.to_string(), String::new()));
}

/// Разбить текст на блоки кода из ```-ограждений: (метка_языка, код).
fn code_blocks_of(text: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut rest = text;
    while let Some(a) = rest.find("```") {
        let after = &rest[a + 3..];
        let (body, next) = match after.find("```") {
            Some(b) => (&after[..b], &after[b + 3..]),
            None => (after, ""),
        };
        // убрать метку языка в первой строке («rust», «python», …), если она короткая
        let (tag, body) = match body.find('\n') {
            Some(nl) => {
                let first = body[..nl].trim();
                let looks_lang = !first.is_empty()
                    && first.chars().count() <= 16
                    && first.chars().all(|c| c.is_ascii_alphanumeric() || c == '#' || c == '+' || c == '-' || c == '_');
                if looks_lang { (first.to_lowercase(), body[nl + 1..].trim_end().to_string()) } else { (String::new(), body.trim_end().to_string()) }
            }
            None => (String::new(), body.trim_end().to_string()),
        };
        if !body.is_empty() {
            out.push((tag, body));
        }
        if next.is_empty() {
            break;
        }
        rest = next;
    }
    out
}

/// Похоже ли на веб-разметку (даже без метки языка)
fn looks_markup(s: &str) -> bool {
    let l = s.to_lowercase();
    l.contains("<!doctype") || l.contains("<html") || l.contains("<head") || l.contains("<body")
        || l.contains("<svg") || l.contains("<div") || l.contains("<canvas") || l.contains("<style")
        || l.contains("<script") || l.contains("<button") || l.contains("<input") || l.contains("<a ")
}

/// Собрать полный HTML-документ из веб-блоков последнего ответа ИИ.
/// html — как есть; css — в <style>; js — в <script>. Не-веб блоки игнорируются.
fn assemble_web_doc(blocks: &[(String, String)]) -> Option<String> {
    let mut html = String::new();
    let mut css = String::new();
    let mut js = String::new();
    for (lang, code) in blocks {
        let l = lang.trim().to_lowercase();
        if matches!(l.as_str(), "html" | "htm" | "xhtml" | "svg") {
            html.push_str(code.trim());
            html.push('\n');
        } else if matches!(l.as_str(), "css" | "scss" | "less") {
            css.push_str(code);
            css.push('\n');
        } else if matches!(l.as_str(), "js" | "javascript" | "mjs") {
            js.push_str(code);
            js.push('\n');
        } else if looks_markup(code) {
            // блок без (или с неизвестной) метки, но с разметкой — считаем веб-фрагментом
            html.push_str(code.trim());
            html.push('\n');
        }
    }
    if html.trim().is_empty() && css.trim().is_empty() && js.trim().is_empty() {
        return None; // не веб — панель покажет подсвеченный код
    }
    const BASE: &str = "html,body{margin:0;padding:0}body{background:#f7f4ec;color:#26241f;font-family:'Segoe UI',system-ui,sans-serif}";
    let low = html.to_lowercase();
    if low.contains("<!doctype") || low.contains("<html") {
        // ИИ дал целый документ — вставляем css/js внутрь него
        let mut doc = html.trim().to_string();
        if !css.trim().is_empty() {
            let tag = format!("<style>\n{css}</style>\n");
            if let Some(i) = doc.to_lowercase().find("</head>") {
                doc.insert_str(i, &tag);
            } else {
                doc = format!("{tag}{doc}");
            }
        }
        if !js.trim().is_empty() {
            let tag = format!("\n<script>\n{js}</script>");
            if let Some(i) = doc.to_lowercase().rfind("</body>") {
                doc.insert_str(i, &tag);
            } else {
                doc.push_str(&tag);
            }
        }
        Some(doc)
    } else {
        // фрагмент — оборачиваем в аккуратную «бумажную» оболочку
        let mut doc = String::with_capacity(html.len() + css.len() + js.len() + 512);
        doc.push_str("<!doctype html><html><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">");
        doc.push_str(&format!("<style>\n{BASE}\n{css}</style>"));
        doc.push_str("</head><body>\n");
        if html.trim().is_empty() {
            if js.trim().is_empty() {
                doc.push_str("<div style=\"padding:26px;font-size:13px;opacity:.55\">ИИ выдал только стили — попроси его добавить HTML и скрипт.</div>");
            }
            // только скрипт (например Three.js): даём пустую страницу — скрипт сам создаст канвас/сцену
        } else {
            doc.push_str(&html);
        }
        if !js.trim().is_empty() {
            doc.push_str(&format!("\n<script>\ntry{{\n{js}\n}}catch(e){{document.body.insertAdjacentHTML('beforeend','<pre style=\"position:fixed;left:8px;bottom:8px;max-width:70%;padding:8px 10px;background:#3a1c1a;color:#f3b8b2;border-radius:8px;font:12px system-ui;white-space:pre-wrap\">'+String(e && e.stack || e)+'</pre>')}}</script>\n"));
        }
        doc.push_str("</body></html>");
        Some(doc)
    }
}


/// HTML прямо в тексте ответа без тройных кавычек (часть моделей отдаёт документ «как есть»).
/// Вырезаем от <!doctype>/<html>/<head>/<body> до </html> (или до конца сообщения — при стриминге).
fn unfenced_web_doc(text: &str) -> Option<String> {
    let low = text.to_lowercase();
    let start = low
        .find("<!doctype")
        .or_else(|| low.find("<html"))
        .or_else(|| low.find("<head"))
        .or_else(|| low.find("<body"))?;
    let end = low.rfind("</html>").map(|i| i + "</html>".len()).unwrap_or(text.len());
    let frag = text[start..end].trim();
    if frag.len() < 24 || !looks_markup(frag) {
        return None;
    }
    if frag.to_lowercase().contains("<html") {
        Some(frag.to_string())
    } else {
        // кусок без обёртки (<head>/<body> отдают не все модели аккуратно) — достраиваем каркас
        Some(format!("<!doctype html><html>\n{frag}\n</html>"))
    }
}

impl App {
    fn s(&self, v: i32) -> i32 {
        (v as f32 * self.scale).round() as i32
    }
    fn r(&self, l: i32, t: i32, w: i32, h: i32) -> RECT {
        // всё ниже шапки задано в старых координатах (шапка была выше) — поднимаем;
        // боковая панель свёрнута — содержимое вкладки сдвигается влево (и становится шире)
        let l = if t >= 80 && l >= SB { l + self.dx() } else { l };
        let t = if t >= 80 { t - SHIFT } else { t };
        rect(self.s(l), self.s(t), self.s(l + w), self.s(t + h))
    }
    /// y в пикселях для старой логической координаты (как в `r`)
    fn y(&self, t: i32) -> i32 {
        self.s(if t >= 80 { t - SHIFT } else { t })
    }
    /// кнопки окна в шапке: 0 — свернуть, 1 — развернуть, 2 — закрыть
    fn wbtn_rect(&self, i: usize) -> RECT {
        self.r(self.lw - WBTN_W * (3 - i as i32), 0, WBTN_W, 32)
    }
    fn stamp_rect(&self) -> RECT {
        self.r(self.lw - WBTN_W * 3 - 14 - 70, 6, 70, 28)
    }
    /// ширина боковой панели сейчас
    fn side_hidden(&self) -> bool {
        self.ai_full && self.tab == TAB_AI
    }
    fn sb(&self) -> i32 {
        if self.side_hidden() {
            0
        } else if self.side_compact { SB_C } else { SB }
    }
    /// насколько содержимое сдвинуто влево (панель свёрнута)
    fn dx(&self) -> i32 {
        self.sb() - SB
    }
    /// ширина содержимого вкладки (логическая)
    fn cw(&self) -> i32 {
        self.lw - M - CX - self.dx()
    }
    /// левый/правый край содержимого в пикселях
    fn cl(&self) -> i32 {
        self.s(CX + self.dx())
    }
    fn cr(&self) -> i32 {
        self.s(CX + self.dx() + self.cw())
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
    /// id кнопки вкладки в меню
    fn tab_id(i: usize) -> u32 {
        match i as u8 {
            TAB_DISK => TAB_DISK_ID,
            TAB_WPN => TAB_WPN_ID,
            TAB_SEC => TAB_SEC_ID,
            TAB_ASST => TAB_ASST_ID,
            _ => TAB0 + i as u32,
        }
    }
    /// вкладка по id кнопки
    fn tab_of(id: u32) -> Option<u8> {
        (0..TAB_NAMES.len()).find(|&i| Self::tab_id(i) == id).map(|i| i as u8)
    }
    fn tab_rect(&self, i: usize) -> RECT {
        let y = TAB_Y + self.tab_slot(i) as i32 * (TAB_H + TAB_GAP);
        if self.side_compact {
            self.r(12, y, SB_C - 24, TAB_H)
        } else {
            self.r(M, y, SB - M - 14, TAB_H)
        }
    }
    /// круглая кнопка «‹» на правом краю меню, внизу
    fn side_collapse_rect(&self) -> RECT {
        let d = 30;
        self.r(self.sb() - 6 - d / 2, self.lh + SHIFT - 84, d, d)
    }
    // вкладка «Оружие»
    fn wg_slots(&self) -> u8 {
        weapons::SLOTS.load(Relaxed).clamp(weapons::SLOT_MIN, weapons::SLOT_MAX)
    }
    fn wg_chk_rect(&self, i: usize) -> RECT {
        self.r(CX, 118 + i as i32 * 28, self.cw() - 214, 24)
    }
    fn wg_minus_rect(&self) -> RECT {
        self.r(CX, 260, 44, 40)
    }
    fn wg_count_rect(&self) -> RECT {
        self.r(CX + 48, 260, 52, 40)
    }
    fn wg_plus_rect(&self) -> RECT {
        self.r(CX + 104, 260, 44, 40)
    }
    fn wg_cell_rect(&self, i: usize) -> RECT {
        let (row, col) = ((i / 5) as i32, (i % 5) as i32);
        let gap = 8;
        let w = (self.cw() - gap * 4) / 5;
        self.r(CX + col * (w + gap), 336 + row * 100, w, 92)
    }
    // вкладка «Безопасность»
    fn sec_view_rect(&self, i: usize) -> RECT {
        self.cols(2, i, 112, 32)
    }
    /// 0 — «Начать проверку», 1 — «Защитник Windows», 2 — «В карантин всё опасное»
    fn sec_btn_rect(&self, i: usize) -> RECT {
        self.cols(3, i, 156, 40)
    }
    /// Кнопка «🤖 Спросить ИИ» — в чистом списке ниже статистики, в списке находок — под списком
    fn sec_ai_rect(&self) -> RECT {
        if self.sec_threats.is_empty() {
            self.row(448, 26)
        } else {
            self.row(550, 24)
        }
    }
    /// 0 — «Вернуть всё», 1 — «Очистить карантин»
    fn sec_q_rect(&self, i: usize) -> RECT {
        self.r(CX + self.cw() - 2 * 150 - 6 + i as i32 * 156, 202, 150, 24)
    }
    fn sec_threat_rect(&self, i: usize) -> RECT {
        self.row(252 + i as i32 * 50, 46)
    }
    fn sec_row_btn_rect(&self, i: usize) -> RECT {
        self.r(CX + self.cw() - 122, 252 + i as i32 * 50 + 9, 112, 28)
    }
    fn sec_page_rect(&self, i: usize) -> RECT {
        self.r(CX + self.cw() - 72 + i as i32 * 38, 154, 34, 24)
    }
    fn sec_app_rect(&self, i: usize) -> RECT {
        self.row(186 + i as i32 * 44, 40)
    }
    fn sec_uninstall_rect(&self) -> RECT {
        self.r(CX, 544, 320, 38)
    }
    fn sec_refresh_rect(&self) -> RECT {
        self.r(CX + 328, 544, 170, 38)
    }
    /// Раздел убран из меню (в «Настройках» или по просьбе ИИ). «Кликер» — всегда на месте.
    fn tab_hidden(&self, t: usize) -> bool {
        // «Оружие» скрыто насовсем (колесо переключения работает не так, как нужно) — код вкладки оставлен для будущей переработки
        if t == TAB_WPN as usize {
            return true;
        }
        t != 0 && t < TAB_NAMES.len() && self.settings.x("hide_tabs").split(',').any(|v| v.trim() == t.to_string())
    }
    /// место вкладки в меню (скрытые не занимают места)
    fn tab_slot(&self, t: usize) -> usize {
        (0..t).filter(|&j| !self.tab_hidden(j)).count()
    }
    fn tabs_shown(&self) -> usize {
        (0..TAB_NAMES.len()).filter(|&j| !self.tab_hidden(j)).count()
    }
    unsafe fn set_tab_hidden(&mut self, t: usize, hide: bool) {
        if t == 0 || t >= TAB_NAMES.len() || t == TAB_WPN as usize {
            return;
        }
        let v: Vec<String> =
            (1..TAB_NAMES.len()).filter(|&j| if j == t { hide } else { self.tab_hidden(j) }).map(|j| j.to_string()).collect();
        self.settings.set_x("hide_tabs", &v.join(","));
        if hide && self.tab as usize == t {
            self.tab = TAB_CLICKER;
        }
        self.on_tabs_changed();
    }
    /// Разделы показали/убрали: у скрытой «Записи» не работают её клавиши и «Повтор».
    unsafe fn on_tabs_changed(&mut self) {
        self.reg_hotkeys();
        if self.tab_hidden(TAB_REC as usize) && rec::replay_running() {
            rec::replay_stop();
        }
        self.place_edit();
    }
    /// «zoom», «прицел», «FPS»… → номера вкладок (для команд ИИ)
    fn tabs_from_words(w: &str) -> Vec<usize> {
        let w = w.to_lowercase();
        if w.contains("all") || w.contains("все") || w.contains("всё") {
            return (1..TAB_NAMES.len()).collect();
        }
        let mut v = Vec::new();
        for part in w.split([',', ';', ' ', '/']).filter(|x| !x.is_empty()) {
            let t = TAB_KEYS.iter().position(|k| *k == part).map(|i| i + 1).or_else(|| {
                let pairs: [(&str, usize); 22] = [
                    ("зум", 1),
                    ("где", 2),
                    ("граф", 3),
                    ("fps", 4),
                    ("ускор", 4),
                    ("прицел", 5),
                    ("подбор", 6),
                    ("умн", 6),
                    ("ии", 7),
                    ("запис", 8),
                    ("диск", 9),
                    ("мест", 9),
                    ("памят", 9),
                    ("очист", 9),
                    ("оруж", 10),
                    ("колес", 10),
                    ("безопас", 11),
                    ("вирус", 11),
                    ("майнер", 11),
                    ("помощ", 12),
                    ("ассист", 12),
                    ("скин", 12),
                ];
                pairs.iter().find(|(k, _)| part.contains(k)).map(|(_, t)| *t)
            });
            if let Some(t) = t {
                if !v.contains(&t) {
                    v.push(t);
                }
            }
        }
        v
    }
    /// Карточка Roblox с аватаркой показывается, когда Roblox запущен и мы знаем профиль / игру.
    fn rbx_card(&self) -> bool {
        self.game.is_roblox() && (self.rbx.user_id != 0 || (self.rbx.in_game && !self.rbx.game_name.is_empty()))
    }
    fn side_game_rect(&self) -> RECT {
        let y = TAB_Y + self.tabs_shown() as i32 * (TAB_H + TAB_GAP) + 4;
        if self.side_compact {
            return self.r(13, y + 4, 38, 38);
        }
        let h = if self.rbx_card() { 92 } else { 40 };
        self.r(M, y, SB - M - 14, h)
    }
    fn rbx_prof_rect(&self) -> RECT {
        let g = self.side_game_rect();
        if self.side_compact {
            return g;
        }
        rect(g.left, g.top, g.right, g.top + self.s(50))
    }
    fn rbx_game_rect(&self) -> RECT {
        let g = self.side_game_rect();
        rect(g.left, g.top + self.s(51), g.right, g.bottom)
    }
    fn theme_rect(&self) -> RECT {
        self.r(self.lw - WBTN_W * 3 - 14 - 70 - 10 - 104, 6, 104, 28)
    }
    /// «Настройки» — слева от темы
    fn setbtn_rect(&self) -> RECT {
        self.r(self.lw - WBTN_W * 3 - 14 - 70 - 10 - 104 - 8 - 116, 6, 116, 28)
    }
    /// «↑» — скруглённая янтарная таблетка на правом верхнем углу кнопки «Настройки»
    fn upd_badge_rect(&self) -> RECT {
        let g = self.setbtn_rect();
        let w = self.s(44);
        let h = self.s(21);
        rect(g.right - w - self.s(2), g.top - self.s(8), g.right - self.s(2), g.top - self.s(8) + h)
    }
    /// кнопка «Обновить до vX» на странице «Настройки»
    fn upd_btn_rect(&self) -> RECT {
        self.r(self.cl(), 574, 320, 38)
    }
    // страница «Настройки»
    fn set_tab_rect(&self, i: usize) -> RECT {
        self.cols(2, i % 2, 156 + (i / 2) as i32 * 34, 30)
    }
    fn set_all_rect(&self) -> RECT {
        self.cols(3, 0, 368, 30)
    }
    fn set_back_rect(&self) -> RECT {
        self.cols(3, 2, 368, 30)
    }
    fn set_theme_rect(&self, i: usize) -> RECT {
        self.cols(2, i, 438, 30)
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
        self.r(CX, 474, self.cw() / 2 - 3, 24)
    }
    fn turbo_rect(&self) -> RECT {
        self.r(CX + self.cw() / 2 + 3, 474, self.cw() / 2 - 3, 24)
    }
    // страница «Клики на клавишах»
    fn third_rect(&self, slot: i32, y: i32, h: i32) -> RECT {
        let w = (self.cw() - 12) / 3;
        self.r(CX + slot * (w + 6), y, w, h)
    }
    fn kb_view_rect(&self) -> RECT {
        self.third_rect(0, 552, 36)
    }
    fn afk_view_rect(&self) -> RECT {
        self.third_rect(1, 552, 36)
    }
    fn mac_view_rect(&self) -> RECT {
        self.third_rect(2, 552, 36)
    }
    fn mac_rec_rect(&self) -> RECT {
        self.r(CX, 196, self.cw(), 38)
    }
    fn mac_play_rect(&self) -> RECT {
        self.r(CX, 242, self.cw(), 38)
    }
    fn mac_clr_rect(&self) -> RECT {
        self.r(CX, 288, self.cw(), 26)
    }
    fn afk_trigger_rect(&self) -> RECT {
        self.r(CX, 188, self.cw(), 34)
    }
    fn afk_toggle_rect(&self) -> RECT {
        self.r(CX + self.cw() - 200, 189, 192, 32)
    }
    fn afk_delay_rect(&self, i: usize) -> RECT {
        self.cols(6, i, 262, 34)
    }
    fn afk_screen_rect(&self) -> RECT {
        self.r(CX, 334, self.cw(), 24)
    }
    fn kb_back_rect(&self) -> RECT {
        self.r(CX + self.cw() - 170, 88, 170, 28)
    }
    fn kb_on_rect(&self) -> RECT {
        self.r(CX, 126, self.cw(), 24)
    }
    fn kb_y(&self, i: usize) -> i32 {
        252 + i as i32 * 44
    }
    /// общий запуск: 0 — «Ничего», 1 — «ПКМ», 2 — своя кнопка
    fn kb_trig_rect(&self, i: usize) -> RECT {
        match i {
            0 => self.r(CX + 172, 206, 78, 34),
            1 => self.r(CX + 256, 206, 64, 34),
            _ => self.r(CX + 326, 206, 146, 34),
        }
    }
    fn kb_grp_rect(&self, j: usize) -> RECT {
        let w = (self.cw() - 484 - 6) / 2;
        self.r(CX + 484 + j as i32 * (w + 6), 206, w, 34)
    }
    fn kb_key_rect(&self, i: usize) -> RECT {
        self.r(CX, self.kb_y(i), 150, 38)
    }
    fn kb_btn_rect(&self, i: usize, b: usize) -> RECT {
        self.r(CX + 158 + b as i32 * 80, self.kb_y(i), 74, 38)
    }
    fn kb_ms_rect(&self, i: usize) -> RECT {
        self.r(CX + 400, self.kb_y(i), 116, 38)
    }
    fn kb_rate_rect(&self, i: usize) -> RECT {
        self.r(CX + 526, self.kb_y(i), self.cw() - 526 - 50, 38)
    }
    fn kb_del_rect(&self, i: usize) -> RECT {
        self.r(CX + self.cw() - 40, self.kb_y(i), 40, 38)
    }
    fn kb_add_rect(&self) -> RECT {
        self.r(CX, self.kb_y(self.kb.len()), 240, 34)
    }
    // вкладка «Графика»
    fn gcol_rect(&self, i: usize) -> RECT {
        self.cols(8, i, 114, 30)
    }
    /// «Текст чётче (ClearType)» — справа от подписи про фильтр
    fn monct_rect(&self) -> RECT {
        let y = self.y(146);
        rect(self.cr() - self.s(232), y, self.cr(), y + self.s(20))
    }
    fn rrow_rect(&self, row: i32, i: usize) -> RECT {
        let x0 = CX + 86;
        let w = (CX + self.cw() - x0 - 18) / 4;
        self.r(x0 + i as i32 * (w + 6), 198 + row * 31, w, 26)
    }
    /// галочки «Графики»: три в ряд
    fn rchk_rect(&self, i: usize) -> RECT {
        let w = (self.cw() - 2 * 10) / 3;
        let (col, row) = ((i % 3) as i32, (i / 3) as i32);
        self.r(CX + col * (w + 10), 324 + row * 24, w, 22)
    }
    fn rbtn_rect(&self, i: usize) -> RECT {
        match i {
            0 => self.r(CX, 474, 210, 32),
            1 => self.r(CX + 218, 474, 110, 32),
            _ => self.r(CX + self.cw() - 230, 474, 230, 32),
        }
    }
    fn texopen_rect(&self) -> RECT {
        self.r(CX, 572, 240, 40)
    }
    fn uiopen_rect(&self) -> RECT {
        self.r(CX + 248, 572, 240, 40)
    }
    // страница «Оформление Roblox»
    fn uifont_rect(&self, i: usize) -> RECT {
        self.cols(8, i, 126, 40)
    }
    fn uitint_rect(&self, i: usize) -> RECT {
        self.cols(8, i, 226, 34)
    }
    fn uirow_rect(&self, row: i32, i: usize) -> RECT {
        let x0 = CX + 96;
        let w = (CX + self.cw() - x0 - 18) / 4;
        self.r(x0 + i as i32 * (w + 6), 318 + row * 31, w, 26)
    }
    fn uibtn_rect(&self, i: usize) -> RECT {
        self.cols(3, i, 438, 34)
    }
    fn autors_rect(&self) -> RECT {
        self.r(CX, 606, 520, 24)
    }
    fn uirestart_rect(&self) -> RECT {
        self.r(CX + self.cw() - 170 - 8 - 230, 90, 230, 28)
    }
    // страница «Текстуры и звуки»
    fn texback_rect(&self) -> RECT {
        self.r(CX + self.cw() - 170, 90, 170, 28)
    }
    fn texrep_rect(&self) -> RECT {
        self.r(CX + self.cw() - 170 - 196, 90, 186, 28)
    }
    fn texfix_rect(&self) -> RECT {
        self.r(CX + self.cw() - 250, 158, 250, 24)
    }
    /// «Проверить в Crossroads» — справа в ряду целей (целей всего три)
    fn textry_rect(&self) -> RECT {
        let a = self.texmat_rect(5);
        let b = self.texmat_rect(7);
        rect(a.left, a.top, b.right, b.bottom)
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
    /// звуки: два столбца по четыре
    fn snd_name_rect(&self, row: usize) -> RECT {
        let half = (self.cw() - 14) / 2;
        let col = (row / 4) as i32;
        self.r(CX + col * (half + 14), 364 + (row % 4) as i32 * 32, 96, 28)
    }
    /// вариант `opt` из `n` в ряду звука
    fn snd_rect(&self, row: usize, opt: usize, n: usize) -> RECT {
        let half = (self.cw() - 14) / 2;
        let col = (row / 4) as i32;
        let x0 = CX + col * (half + 14) + 96;
        let n = n.max(1) as i32;
        let w = (half - 96 - 12 - 6 * (n - 1)) / n;
        self.r(x0 + opt as i32 * (w + 6), 364 + (row % 4) as i32 * 32, w, 28)
    }
    /// цвет солнца / луны (под плитками)
    fn texcol_rect(&self, i: usize) -> RECT {
        if i == 0 {
            self.r(CX + 44, 296, 42, 22)
        } else {
            self.r(CX + 94 + (i as i32 - 1) * 32, 296, 26, 22)
        }
    }
    // вкладка «FPS»
    fn restart_rect(&self) -> RECT {
        self.r(CX, 116, 250, 46)
    }
    fn bchk_rect(&self, i: usize) -> RECT {
        self.row(180 + i as i32 * 32, 22)
    }
    fn fps_test_rect(&self) -> RECT {
        self.r(CX + self.cw() - 200, 551, 190, 28)
    }
    /// кнопка «Освободить память сейчас» рядом с «Замерить FPS»
    fn memnow_rect(&self) -> RECT {
        self.r(CX + self.cw() - 400, 551, 190, 28)
    }
    fn undo_rect(&self) -> RECT {
        self.r(CX + self.cw() - 220, 116, 220, 46)
    }
    // вкладка «ИИ-помощник»
    /// окно выше обычного — чат ИИ растёт вниз (всё под ним сдвигается)
    fn ai_dy(&self) -> i32 {
        (self.lh - H0).max(0)
    }
    /// колонка чата: в обычном режиме — всё содержимое; в чистом полноэкранном — левая часть двойного окна
    fn achat(&self) -> (i32, i32) {
        let full = self.cw();
        if self.side_hidden() {
            // слева чат, справа живое превью — между ними разделитель (тянется мышкой)
            let split = self.ai_split.clamp(0.28, 0.72);
            let chat_w = (((full - 10) as f32) * (1.0 - split)).round().max(420.0) as i32;
            (CX, chat_w)
        } else {
            (CX, full)
        }
    }
    fn ai_chat_rect(&self) -> RECT {
        let (al, aw) = self.achat();
        self.r(al, 114, aw, 414 + self.ai_dy())
    }
    /// подсказки-«чипы» внутри пустого чата (пропадают, как только начался разговор)
    fn ai_chips(&self) -> bool {
        ai::CHAT.lock().map(|c| !c.iter().any(|m| m.role == ai::Role::User)).unwrap_or(false) && !montage::live_visible() && !ai::BUSY.load(Relaxed)
    }
    /// панель ИИ-монтажа вверху чата (кадры, шкала, к какой модели обращаемся, что она думает)
    fn ai_live_box(&self) -> RECT {
        let cr = self.ai_chat_rect();
        rect(cr.left + self.s(10), cr.top + self.s(10), cr.right - self.s(10), cr.top + self.s(224))
    }
    fn ai_live_prev(&self) -> RECT {
        let b = self.ai_live_box();
        rect(b.left, b.top, b.left + self.s(300), b.top + self.s(168))
    }
    /// клетка 4×2 в окне кадров: кадры, которые сейчас смотрит ИИ (снизу — полоска «что увидел»)
    fn ai_live_cell(&self, k: usize) -> RECT {
        let p = self.ai_live_prev();
        let g = self.s(4);
        let cw = (p.right - p.left - g * 3) / 4;
        let ch = (p.bottom - p.top - g) / 2;
        let (c, r) = ((k % 4) as i32, (k / 4) as i32);
        let l = p.left + c * (cw + g);
        let t = p.top + r * (ch + g);
        rect(l, t, l + cw, t + ch)
    }
    /// Превью-область внутри превью-панели при монтаже (левая половина тела).
    fn ai_prev_live_prev(&self, p: RECT, hh: i32) -> RECT {
        let ex = self.ai_console_extra();
        let body = rect(p.left + 2, p.top + hh + 1, p.right - 2, p.bottom - 2 - ex);
        let avail = body.right - body.left;
        let pw = (avail * 44 / 100).min(self.s(380)).max(self.s(140));
        rect(body.left, body.top, body.left + pw, body.bottom - self.s(18))
    }
    /// Клетка 4×2 в превью монтажа (те же, что в чате, но относительно области `prev`).
    fn ai_prev_live_cell(&self, prev: RECT, k: usize) -> RECT {
        let g = self.s(4);
        let cw = (prev.right - prev.left - g * 3) / 4;
        let ch = (prev.bottom - prev.top - g) / 2;
        let (c, r) = ((k % 4) as i32, (k / 4) as i32);
        let l = prev.left + c * (cw + g);
        let t = prev.top + r * (ch + g);
        rect(l, t, l + cw, t + ch)
    }
    /// прямоуугольник превью-панели в чистом полноэкранном режиме (справа от чата)
    fn ai_prev_rect(&self) -> RECT {
        let (al, aw) = self.achat();
        let (l, w) = (al + aw + 10, self.cw() - aw - 10);
        self.r(l, 114, w.max(120), 510 + self.ai_dy())
    }
    /// Высота полосы консоли под превью (0 — консоль пуста).
    fn ai_console_extra(&self) -> i32 {
        // полоса нужна и при ошибках, и просто когда живое превью открыто (молча «консоль чистая»)
        if webview2::console_count() > 0 || webview2::active_visible() {
            self.s(20)
        } else {
            0
        }
    }
    /// Тело превью — то, что занимает дочернее окно WebView2 (или код с подсветкой).
    fn ai_prev_body(&self) -> RECT {
        let p = self.ai_prev_rect();
        let hh = self.s(46);
        let ex = self.ai_console_extra();
        // место под футер зарезервировано всегда (геометрия не зависит от содержимого чата — иначе дёрганье при вводе)
        let ft = if p.right - p.left >= self.s(300) { self.s(50) } else { 0 };
        rect(p.left + 2, p.top + hh + 1, p.right - 2, p.bottom - 2 - ex - ft)
    }
    /// тонкая полоса-разделитель между чатом и превью (зона захвата мышкой)
    fn ai_split_rect(&self) -> RECT {
        let (al, aw) = self.achat();
        self.r(al + aw + 1, 114, 8, 510 + self.ai_dy())
    }
    /// кнопки в футере под превью (там было пусто): во всю ширину, большие;
    /// для HTML — «Копировать» слева и «Открыть в браузере» справа поровну, иначе «Копировать» одна
    fn ai_prev_btns(&self, web: bool) -> (RECT, Option<RECT>) {
        let p = self.ai_prev_rect();
        let ex = self.ai_console_extra();
        let (t, b) = (p.bottom - 2 - ex - self.s(44), p.bottom - 2 - ex - self.s(6));
        let gap = self.s(10);
        if web {
            let w = (p.right - p.left - self.s(20) - gap) / 2;
            let copy = rect(p.left + self.s(10), t, p.left + self.s(10) + w, b);
            let open = rect(copy.right + gap, t, p.right - self.s(10), b);
            (copy, Some(open))
        } else {
            (rect(p.left + self.s(10), t, p.right - self.s(10), b), None)
        }
    }
    /// можно ли открыть код в браузере как страницу (HTML/SVG)
    fn ai_code_web(lang: &str, code: &str) -> bool {
        match lang {
            "html" | "htm" | "svg" | "xhtml" => return true,
            _ => {}
        }
        let l = code.to_lowercase();
        l.contains("<!doctype") || l.contains("<html") || l.contains("<svg") || l.contains("<body")
    }

    fn ai_q_rect(&self, i: usize) -> RECT {
        let cr = self.ai_chat_rect();
        let (pad, g) = (self.s(14), self.s(8));
        let n = AI_QUESTIONS.len() as i32;
        let w = (cr.right - cr.left - pad * 2 - g * (n - 1)) / n;
        let l = cr.left + pad + i as i32 * (w + g);
        rect(l, cr.bottom - pad - self.s(32), l + w, cr.bottom - pad)
    }
    fn ai_input_rect(&self) -> RECT {
        let (al, aw) = self.achat();
        self.r(al, 540 + self.ai_dy(), aw - 108, 44)
    }
    fn ai_mic_rect(&self) -> RECT {
        let (al, aw) = self.achat();
        self.r(al + aw - 100, 540 + self.ai_dy(), 46, 44)
    }
    /// нижняя строка чата: справа налево настройки → очистить → на весь экран → копировать код;
    /// слева остаётся флажок авто-режима. Возвращает (копировать?, на весь экран, очистить, настройки, иконка?, авто)
    fn ai_bottom_row(&self) -> (Option<RECT>, RECT, RECT, RECT, bool, RECT) {
        let (al, aw) = self.achat();
        let y = 598 + self.ai_dy();
        let h = 26;
        let narrow = aw < 560;
        let set_w = if narrow { 46 } else { 250 };
        let clr_w = if narrow { 96 } else { 120 };
        let full_w = if narrow { 100 } else { 116 };
        let mut x = al + aw;
        // справа налево
        x -= set_w;
        let settings_l = x;
        x -= 8;
        x -= clr_w;
        let clear_l = x;
        x -= 8;
        x -= full_w;
        let full_l = x;
        x -= 8;
        let has_copy = self.ai_last_code().is_some();
        let copy_l = if has_copy {
            x -= 134;
            let l = x;
            x -= 8;
            Some(l)
        } else {
            None
        };
        let copy = copy_l.map(|l| self.r(l, y, 134, h));
        let full = self.r(full_l, y, full_w, h);
        let clear = self.r(clear_l, y, clr_w, h);
        let settings = self.r(settings_l, y, set_w, h);
        // флажок слева: от левого края до первого элемента (или края, если места нет)
        let auto_right = (x + 8).clamp(al, al + aw);
        let auto = self.r(al, 600 + self.ai_dy(), (auto_right - al).max(0), 22);
        (copy, full, clear, settings, narrow, auto)
    }

    fn ai_send_rect(&self) -> RECT {
        let (al, aw) = self.achat();
        self.r(al + aw - 46, 540 + self.ai_dy(), 46, 44)
    }
    fn ai_auto_rect(&self) -> RECT {
        if self.ai_view == 1 {
            self.row(476, 22)
        } else {
            self.ai_bottom_row().5
        }
    }
    // «Ключ и модель»
    fn ai_prov_rect(&self, i: usize) -> RECT {
        self.cols(5, i, 114, 48)
    }
    fn ai_keybox_rect(&self) -> RECT {
        self.r(CX, 232, self.cw() - 400, 40)
    }
    fn ai_paste_rect(&self) -> RECT {
        self.r(CX + self.cw() - 392, 232, 120, 40)
    }
    fn ai_getkey_rect(&self) -> RECT {
        self.r(CX + self.cw() - 264, 232, 264, 40)
    }
    fn ai_test_rect(&self) -> RECT {
        self.r(CX, 282, 200, 38)
    }
    fn ai_mprev_rect(&self) -> RECT {
        self.r(CX, 352, 44, 40)
    }
    fn ai_mbox_rect(&self) -> RECT {
        self.r(CX + 50, 352, self.cw() - 50 - 230, 40)
    }
    fn ai_mnext_rect(&self) -> RECT {
        self.r(CX + self.cw() - 224, 352, 44, 40)
    }
    fn ai_mrefresh_rect(&self) -> RECT {
        self.r(CX + self.cw() - 174, 352, 174, 40)
    }
    fn ai_long_rect(&self) -> RECT {
        self.row(448, 22)
    }
    fn ai_back_rect(&self) -> RECT {
        self.r(CX, 524, 250, 46)
    }
    fn ai_gh_paste_rect(&self) -> RECT {
        let l = self.ai_back_rect().right + self.s(14);
        rect(l, self.y(548), l + self.s(150), self.y(570))
    }
    fn ai_gh_clear_rect(&self) -> RECT {
        let l = self.ai_back_rect().right + self.s(14) + self.s(162);
        rect(l, self.y(548), l + self.s(110), self.y(570))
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
        self.r(CX, 314, self.cw() - 198, 44)
    }
    fn xpick_rect(&self) -> RECT {
        self.r(CX + self.cw() - 190, 314, 190, 44)
    }
    fn xprev_rect(&self) -> RECT {
        self.r(CX, 384, 210, 130)
    }
    fn xcur_rect(&self) -> RECT {
        self.r(CX + 226, 384, self.cw() - 226, 38)
    }
    /// «Помощник» — своя вкладка: всё на виду, без «Прицела». Слева настройки, справа — живой предпросмотр.
    fn asst_lcw(&self) -> i32 {
        // левая колонка (параметры); правые ~252 логических пикселя — под предпросмотр
        (self.cw() - 268).max(300)
    }
    fn asst_lc(&self, y: i32, h: i32) -> RECT {
        self.r(CX, y, self.asst_lcw(), h)
    }
    fn asst_rc_x(&self) -> i32 {
        CX + self.asst_lcw() + 16
    }
    fn asst_rcw(&self) -> i32 {
        self.cw() - self.asst_lcw() - 16
    }
    fn asst_rc(&self, y: i32, h: i32) -> RECT {
        self.r(self.asst_rc_x(), y, self.asst_rcw(), h)
    }
    fn asst_en_rect(&self) -> RECT {
        self.asst_lc(112, 22)
    }
    fn asst_skin_rect(&self) -> RECT {
        self.asst_lc(138, 22)
    }
    fn asst_hide_rect(&self) -> RECT {
        self.asst_lc(160, 22)
    }
    fn asst_shot_rect(&self) -> RECT {
        self.asst_lc(182, 22)
    }
    fn asst_bubble_rect(&self) -> RECT {
        self.asst_lc(224, 22)
    }
    fn asst_fx_rect(&self) -> RECT {
        self.asst_lc(250, 22)
    }
    fn asst_kill_rect(&self) -> RECT {
        self.asst_lc(334, 22)
    }
    fn asst_kreset_rect(&self) -> RECT {
        self.r(CX + self.asst_lcw() - 120, 334, 120, 22)
    }
    fn asst_kill_note_rect(&self) -> RECT {
        self.asst_lc(360, 40)
    }
    fn asst_alpha_rect(&self, i: usize) -> RECT {
        let w = (self.asst_lcw() - 3 * 6) / 4;
        self.r(CX + i as i32 * (w + 6), 434, w, 26)
    }
    fn asst_size_rect(&self, i: usize) -> RECT {
        let w = (self.asst_lcw() - 2 * 8) / 3;
        self.r(CX + i as i32 * (w + 8), 492, w, 30)
    }
    fn asst_corner_rect(&self, i: usize) -> RECT {
        let w = (self.asst_lcw() - 3 * 6) / 4;
        self.r(CX + i as i32 * (w + 6), 554, w, 30)
    }
    fn asst_prev_rect(&self) -> RECT {
        self.asst_rc(112, 210)
    }
    fn asst_body_rect(&self) -> RECT {
        self.asst_rc(330, 148)
    }
    fn asst_count_rect(&self) -> RECT {
        self.asst_rc(486, 22)
    }
    fn asst_say_rect(&self) -> RECT {
        self.asst_rc(516, 32)
    }
    /// «Помощник»: «шапка» раздела в колонке (волосяная линия не заезжает на соседнюю колонку)
    unsafe fn label2(&self, hdc: HDC, txt: &str, x: i32, y: i32, w: i32) {
        let r = self.r(x, y, w, 16);
        let o = self.s(1).max(1);
        let halo = if dark() { rgb(44, 33, 26) } else { rgb(251, 246, 237) };
        for (dx, dy) in [(-o, 0), (o, 0), (0, -o), (0, o)] {
            let sh = rect(r.left + dx, r.top + dy, r.right + dx, r.bottom + dy);
            text_ex(hdc, txt, &sh, self.fonts.label, halo, DT_LEFT | DT_SINGLELINE | DT_VCENTER, self.s(2).max(1));
        }
        text_ex(hdc, txt, &r, self.fonts.label, INK2(), DT_LEFT | DT_SINGLELINE | DT_VCENTER, self.s(2).max(1));
        let tw = text_width(hdc, txt, self.fonts.label) + txt.chars().count() as i32 * self.s(2).max(1);
        fill(hdc, &rect((r.left + tw + self.s(10)).min(r.right - 1), (r.top + r.bottom) / 2, r.right, (r.top + r.bottom) / 2 + 1), LINE());
    }
    /// кнопка «все галочки Графики» — справа в строке заголовка секции
    fn gfxall_rect(&self) -> RECT {
        self.r(CX + self.cw() - 205, 174, 205, 20)
    }
    /// кнопка-переход на «Умный подбор» в свёрнутом виде
    fn gfxsmart_rect(&self) -> RECT {
        self.r(CX + 12, 396, 300, 38)
    }
    // вкладка «Умный подбор»
    fn smart_live_rect(&self) -> RECT {
        self.row(354, 22)
    }
    fn smart_apply_rect(&self) -> RECT {
        self.r(CX, 410, 300, 46)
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
        if !self.side_hidden() {
            for i in 0..TAB_NAMES.len() {
                if !self.tab_hidden(i) {
                    v.push((Self::tab_id(i), self.tab_rect(i)));
                }
            }
        }
        match self.tab {
            TAB_WPN => {
                v.push((WG_EN, self.wg_chk_rect(0)));
                v.push((WG_GAME, self.wg_chk_rect(1)));
                v.push((WG_SWALLOW, self.wg_chk_rect(2)));
                v.push((WG_HUD, self.wg_chk_rect(3)));
                v.push((WG_MINUS, self.wg_minus_rect()));
                v.push((WG_PLUS, self.wg_plus_rect()));
                for i in 0..self.wg_slots() as usize {
                    v.push((WG_SLOT0 + i as u32, self.wg_cell_rect(i)));
                }
            }
            TAB_SEC => {
                for i in 0..2 {
                    v.push((SEC_VIEW0 + i as u32, self.sec_view_rect(i)));
                }
                if self.sec_view == 0 {
                    v.push((SEC_SCAN, self.sec_btn_rect(0)));
                    v.push((SEC_DEFENDER, self.sec_btn_rect(1)));
                    if self.sec_threats.iter().any(|t| t.high) {
                        v.push((SEC_DELALL, self.sec_btn_rect(2)));
                    }
                    if self.sec_quarantine_n > 0 {
                        v.push((SEC_RESTORE, self.sec_q_rect(0)));
                        v.push((SEC_PURGE, self.sec_q_rect(1)));
                    }
                    v.push((SEC_AI, self.sec_ai_rect()));
                    for i in 0..self.sec_threats.len().min(SEC_ROWS) {
                        v.push((SEC_DEL0 + i as u32, self.sec_row_btn_rect(i)));
                    }
                } else {
                    if self.sec_apps.len() > APP_ROWS {
                        v.push((SEC_UP, self.sec_page_rect(0)));
                        v.push((SEC_DOWN, self.sec_page_rect(1)));
                    }
                    for i in 0..self.sec_apps.len().saturating_sub(self.sec_apps_scroll).min(APP_ROWS) {
                        v.push((SEC_APP0 + i as u32, self.sec_app_rect(i)));
                    }
                    v.push((SEC_UNINSTALL, self.sec_uninstall_rect()));
                    v.push((SEC_REFRESH, self.sec_refresh_rect()));
                }
            }
            TAB_SET => {
                let mut slot = 0usize;
                for i in 0..TAB_KEYS.len() {
                    let t = i + 1;
                    if t == TAB_WPN as usize {
                        continue;
                    }
                    v.push((SET_TAB0 + i as u32, self.set_tab_rect(slot)));
                    slot += 1;
                }
                v.push((SET_ALL, self.set_all_rect()));
                v.push((SET_BACK, self.set_back_rect()));
                for i in 0..2 {
                    v.push((SET_THEME0 + i as u32, self.set_theme_rect(i)));
                }
                if update::available().is_some() {
                    v.push((SET_UPDATE, self.upd_btn_rect()));
                }
            }
            TAB_REC if self.rec_view == 2 => {
                v.push((SH_BACK, self.ed_back_rect()));
                for i in 0..6 {
                    v.push((SH_T0 + i as u32, self.sh_t_rect(i)));
                }
            }
            TAB_CLICKER if self.click_view == 1 => {
                v.push((KB_BACK, self.kb_back_rect()));
                v.push((KB_ON, self.kb_on_rect()));
                for i in 0..3 {
                    v.push((KB_TRIG0 + i as u32, self.kb_trig_rect(i)));
                }
                if keyclick::TRIGGER.load(Relaxed) != 0 {
                    for j in 0..2 {
                        v.push((KB_GRP0 + j as u32, self.kb_grp_rect(j)));
                    }
                }
                for i in 0..self.kb.len() {
                    v.push((KB_KEY0 + i as u32, self.kb_key_rect(i)));
                    for b in 0..3 {
                        v.push((KB_BTN0 + (i * 3 + b) as u32, self.kb_btn_rect(i, b)));
                    }
                    v.push((KB_DEL0 + i as u32, self.kb_del_rect(i)));
                }
                if self.kb.len() < keyclick::MAX {
                    v.push((KB_ADD, self.kb_add_rect()));
                }
            }
            TAB_CLICKER if self.click_view == 2 => {
                v.push((KB_BACK, self.kb_back_rect()));
                if SHARED.trigger.load(Relaxed) != TRIGGER_TOGGLE {
                    v.push((AFK_TOGGLE, self.afk_toggle_rect()));
                }
                for i in 0..AFK_DELAYS.len() {
                    v.push((AFK_DELAY0 + i as u32, self.afk_delay_rect(i)));
                }
                v.push((AFK_SCREEN, self.afk_screen_rect()));
            }
            TAB_CLICKER if self.click_view == 3 => {
                v.push((KB_BACK, self.kb_back_rect()));
                v.push((MAC_REC, self.mac_rec_rect()));
                if macrorec::count() > 0 || macrorec::playing() {
                    v.push((MAC_PLAY, self.mac_play_rect()));
                }
                if macrorec::count() > 0 && !macrorec::recording() {
                    v.push((MAC_CLR, self.mac_clr_rect()));
                }
            }
            TAB_CLICKER => {
                v.push((KB_VIEW, self.kb_view_rect()));
                v.push((AFK_VIEW, self.afk_view_rect()));
                v.push((MAC_VIEW, self.mac_view_rect()));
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
            TAB_REC if self.rec_view == 1 => {
                v.push((ED_BACK, self.ed_back_rect()));
                v.push((ED_DIR, self.ed_dir_rect()));
                if self.ed_dur > 0 {
                    v.push((ED_BAR, self.ed_bar_rect()));
                    v.push((ED_PLAY, self.ed_play_rect()));
                    v.push((ED_AIMT, self.ed_ai_rect()));
                    v.push((ED_SAVE, self.ed_save_rect()));
                    // щелчок по самому видео — пауза/смотреть
                    v.push((ED_PLAY, self.ed_prev_rect()));
                }
            }
            TAB_REC if self.rec_view == 3 => {
                v.push((REC_SET_BACK, self.ed_back_rect()));
                v.push((REC_CUR, self.rec_chk_rect(0)));
                v.push((REC_AUDIO, self.rec_chk_rect(1)));
                v.push((REC_MIC, self.rec_chk_rect(2)));
                v.push((REC_CROP, self.rec_chk_rect(3)));
                v.push((REC_OVL, self.rec_chk_rect(4)));
                v.push((REC_WM, self.rec_chk_rect(5)));
                v.push((REC_HUD, self.rec_chk_rect(6)));
                v.push((REC_XHIDE, self.rec_chk_rect(7)));
                v.push((REC_CLEAN, self.rec_chk_rect(8)));
                for i in 0..2 {
                    v.push((REC_FPS0 + i as u32, self.rec_opt_rect(i)));
                }
                for i in 0..3 {
                    v.push((REC_Q0 + i as u32, self.rec_opt_rect(2 + i)));
                }
                for i in 0..2 {
                    v.push((REC_HK0 + i as u32, self.rec_hk_rect(i)));
                }
                v.push((REC_RPL_HK, self.rec_hk_rect(2)));
                for i in 0..RPL_LENS.len() {
                    v.push((REC_RPL_LEN0 + i as u32, self.rpl_len_rect(i)));
                }
                for i in 0..disk::drives().len().min(3) {
                    v.push((REC_DRV0 + i as u32, self.rec_drv_rect(i)));
                }
                v.push((REC_FOLDER, self.rec_folder_rect()));
                if rec::out_dir() != rec::default_out_dir() {
                    v.push((REC_RESET, self.rec_reset_rect()));
                }
            }
            TAB_REC => {
                v.push((REC_GO, self.rec_go_rect()));
                v.push((REC_SHOT, self.rec_shot_rect()));
                v.push((REC_SETS, self.rec_sets_rect()));
                v.push((REC_WM_Q, self.rec_wm_quick_rect()));
                v.push((REC_RPL_ON, self.rpl_chk_rect()));
                if rec::replay_running() {
                    v.push((REC_RPL_SAVE, self.rpl_save_rect()));
                }
                if self.rec_sel.len() >= 2 || self.rec_joining {
                    v.push((REC_JOIN, self.rec_join_rect()));
                }
                if !self.rec_files.is_empty() {
                }
                v.push((REC_AIMT, self.rec_aimt_rect()));
                {
                    let sc = self.rec_scroll_vis();
                    let mut i = 0usize;
                    while sc + i < self.rec_files.len() && i < self.rec_n() {
                        v.push((REC_SHARE0 + i as u32, self.rec_share_rect(i)));
                        v.push((REC_DIR0 + i as u32, self.rec_dir_rect(i)));
                        v.push((REC_SEL0 + i as u32, self.rec_sel_rect(i)));
                        v.push((REC_FILE0 + i as u32, self.rec_file_rect(i)));
                        i += 1;
                    }
                    v.push((REC_FOLDER, self.rec_folder_list_rect()));
                }
            }
            TAB_ASST => {
                v.push((ASST_EN, self.asst_en_rect()));
                v.push((ASST_SKIN, self.asst_skin_rect()));
                v.push((ASST_HIDE, self.asst_hide_rect()));
                v.push((ASST_SHOT, self.asst_shot_rect()));
                v.push((ASST_BUBBLE, self.asst_bubble_rect()));
                v.push((ASST_FX, self.asst_fx_rect()));
                v.push((ASST_KILL, self.asst_kill_rect()));
                v.push((ASST_KRESET, self.asst_kreset_rect()));
                for i in 0..4 {
                    v.push((ASST_A0 + i as u32, self.asst_alpha_rect(i)));
                }
                for i in 0..3 {
                    v.push((ASST_SZ0 + i as u32, self.asst_size_rect(i)));
                }
                for i in 0..4 {
                    v.push((ASST_COR0 + i as u32, self.asst_corner_rect(i)));
                }
                v.push((ASST_SAY, self.asst_say_rect()));
            }
            TAB_DISK => {
                let ds = disk::drives().len().min(4);
                for i in 0..ds {
                    v.push((DSK_DRV0 + i as u32, self.dsk_drv_rect(i, ds)));
                }
                for i in 0..disk::CAT_NAMES.len() {
                    v.push((DSK_CAT0 + i as u32, self.dsk_cat_rect(i)));
                }
                v.push((DSK_CLEAN, self.dsk_clean_rect()));
                v.push((DSK_APPS, self.dsk_apps_rect()));
                let other = disk::other_drive(disk::system_letter()).is_some();
                for (i, b) in disk::big().iter().take(self.dsk_n()).enumerate() {
                    v.push((DSK_OPEN0 + i as u32, self.dsk_open_rect(i)));
                    if b.kf.is_some() && other {
                        v.push((DSK_MOVE0 + i as u32, self.dsk_move_rect(i)));
                    }
                }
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
            TAB_GFX if self.gfx_view == 2 => {
                v.push((TEXBACK, self.texback_rect()));
                v.push((RESTART, self.uirestart_rect()));
                for i in 0..8 {
                    v.push((UIFONT0 + i as u32, self.uifont_rect(i)));
                    v.push((UITINT0 + i as u32, self.uitint_rect(i)));
                }
                for i in 0..4 {
                    v.push((UITR0 + i as u32, self.uirow_rect(0, i)));
                    v.push((UITS0 + i as u32, self.uirow_rect(1, i)));
                }
                v.push((UISKY, self.uibtn_rect(0)));
                v.push((UICUR, self.uibtn_rect(1)));
                v.push((UITHEME, self.uibtn_rect(2)));
                v.push((UIAUTORS, self.autors_rect()));
            }
            TAB_GFX if self.gfx_view == 1 => {
                v.push((TEXBACK, self.texback_rect()));
                v.push((RBXREPORT, self.texrep_rect()));
                v.push((UIAUTORS, self.autors_rect()));
                if self.tex_stale || self.auto_rs != 0 || self.restarting {
                    v.push((RESTART, self.texfix_rect()));
                } else if self.tex_warn().is_some() {
                    v.push((TEXFIX, self.texfix_rect()));
                }
                if let Some((imgs, snds, _)) = &self.tex_scan {
                    if !imgs.is_empty() || !snds.is_empty() {
                        v.push((TEXTRY, self.textry_rect()));
                    }
                    for i in 0..imgs.len().min(5) {
                        v.push((TEXMAT0 + i as u32, self.texmat_rect(i)));
                    }
                    if !imgs.is_empty() {
                        for i in 0..8 {
                            v.push((TEXPAT0 + i as u32, self.texpat_rect(i)));
                        }
                        if self.tex_colored() {
                            for i in 0..=8 {
                                v.push((TEXCOL0 + i as u32, self.texcol_rect(i)));
                            }
                        }
                    }
                    for (row, sid) in snds.iter().take(SND_ROWS).enumerate() {
                        let n = Self::snd_opts(sid).len();
                        for opt in 0..n {
                            v.push((SND0 + (row * 4 + opt) as u32, self.snd_rect(row, opt, n)));
                        }
                    }
                }
            }
            TAB_GFX => {
                v.push((MONCT, self.monct_rect()));
                for i in 0..game::COLOR_NAMES.len() {
                    v.push((GCOL0 + i as u32, self.gcol_rect(i)));
                }
                for i in 0..4 {
                    v.push((RQ0 + i as u32, self.rrow_rect(0, i)));
                    v.push((RT0 + i as u32, self.rrow_rect(1, i)));
                    v.push((RM0 + i as u32, self.rrow_rect(2, i)));
                    v.push((RREN0 + i as u32, self.rrow_rect(3, i)));
                }
                v.push((GFXALL, self.gfxall_rect()));
                if self.settings.x("gfx_all") == "1" {
                    for (i, id) in GFX_CHECKS.iter().enumerate() {
                        v.push((*id, self.rchk_rect(i)));
                    }
                } else {
                    v.push((GFXSMART, self.gfxsmart_rect()));
                }
                v.push((RPOTATO, self.rbtn_rect(0)));
                v.push((RRESET, self.rbtn_rect(1)));
                v.push((RESTART, self.rbtn_rect(2)));
                v.push((TEXOPEN, self.texopen_rect()));
                v.push((UIOPEN, self.uiopen_rect()));
            }
            TAB_AI if self.ai_view == 1 => {
                for i in 0..ai::PROVIDERS.len() {
                    v.push((AI_PROV0 + i as u32, self.ai_prov_rect(i)));
                }
                if self.settings.ai_provider != 0 {
                    v.push((AI_PASTE, self.ai_paste_rect()));
                    v.push((AI_GETKEY, self.ai_getkey_rect()));
                }
                v.push((AI_GHPASTE, self.ai_gh_paste_rect()));
                if !self.settings.ai_github.trim().is_empty() {
                    v.push((AI_GHCLEAR, self.ai_gh_clear_rect()));
                }
                v.push((AI_MPREV, self.ai_mprev_rect()));
                v.push((AI_MNEXT, self.ai_mnext_rect()));
                v.push((AI_MREFRESH, self.ai_mrefresh_rect()));
                v.push((AI_TEST, self.ai_test_rect()));
                v.push((AI_LONG, self.ai_long_rect()));
                v.push((AI_AUTO, self.ai_auto_rect()));
                v.push((AI_BACK, self.ai_back_rect()));
            }
            TAB_AI => {
                if self.ai_chips() {
                    for i in 0..AI_QUESTIONS.len() {
                        v.push((AI_Q0 + i as u32, self.ai_q_rect(i)));
                    }
                }
                {
                    let (copy, full, clear, settings, _icon, auto) = self.ai_bottom_row();
                    if let Some(r) = copy {
                        v.push((AI_COPY, r));
                    }
                    v.push((AI_FULL, full));
                    v.push((AI_CLEAR, clear));
                    v.push((AI_MIC, self.ai_mic_rect()));
                    v.push((AI_SEND, self.ai_send_rect()));
                    v.push((AI_SETTINGS, settings));
                    if auto.right - auto.left >= self.s(60) {
                        v.push((AI_AUTO, auto));
                    }
                }
                if self.side_hidden() {
                    if self.ai_prev_rect().right - self.ai_prev_rect().left >= self.s(300) {
                        if let Some((lang, code)) = self.ai_last_code_full() {
                            let web = Self::ai_code_web(&lang, &code);
                            let (copy, open) = self.ai_prev_btns(web);
                            v.push((AI_PCOPY, copy));
                            if let Some(o) = open {
                                v.push((AI_OPENB, o));
                            }
                        }
                    }
                    v.push((AI_SPLIT, self.ai_split_rect()));
                }
            }
            TAB_BOOST => {
                v.push((UNDO, self.undo_rect()));
                v.push((RESTART, self.restart_rect()));
                v.push((FPS_TEST, self.fps_test_rect()));
                v.push((MEMNOW, self.memnow_rect()));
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
            _ => {
                for i in 0..2 {
                    v.push((WHERE0 + i as u32, self.where_rect(i)));
                }
                v.push((PICK, self.pick_rect()));
                v.push((HIDCUR, self.hidcur_rect()));
                v.push((IND, self.ind_rect()));
            }
        }
        v.push((STAMP, self.stamp_rect()));
        if !self.side_hidden() {
            v.push((SIDETAB, self.side_collapse_rect()));
        }
        v.push((THEME, self.theme_rect()));
        if update::available().is_some() {
            v.push((SET_UPDATE, self.upd_badge_rect()));
        }
        if self.tab == TAB_AI {
            // «файлы» ИИ: сначала кнопки копирования (они внутри заголовков и должны иметь приоритет)
            let ch = self.code_hits.borrow();
            for h in ch.iter().filter(|h| h.id >= AI_CODECOPY0) {
                v.push((h.id, h.rect));
            }
            for h in ch.iter().filter(|h| h.id < AI_CODECOPY0) {
                v.push((h.id, h.rect));
            }
        }
        v.push((SETBTN, self.setbtn_rect()));
        for i in 0..3 {
            v.push((WBTN0 + i as u32, self.wbtn_rect(i)));
        }
        if self.rbx_card() && !self.side_hidden() {
            v.push((RBXPROF, self.rbx_prof_rect()));
            if self.rbx.in_game && self.rbx.place_id != 0 && !self.side_compact {
                v.push((RBXGAME, self.rbx_game_rect()));
            }
        }
        v
    }

    fn hit(&self, x: i32, y: i32) -> u32 {
        self.items().into_iter().find(|(_, r)| contains(r, x, y)).map(|(id, _)| id).unwrap_or(0)
    }

    fn invalidate(&self) {
        // окно двигают мышкой — картинка та же, перерисуем, когда отпустят (иначе перетаскивание лагает)
        if self.sizemove.get() && !self.sized.get() {
            self.deferred.set(true);
            return;
        }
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
        // окно растёт — содержимое просто РАСКЛАДЫВАЕТСЯ шире (без «зума» как у картинки): масштаб только DPI
        let dpi = GetDpiForWindow(self.hwnd).max(96) as f32 / 96.0;
        let target = dpi;
        let dpi_same = (dpi - self.dpi_seen).abs() < 0.001;
        self.dpi_seen = dpi;
        // развернул / прилепил к краю — крупнеет плавно; тянешь мышкой или окно уменьшается — сразу
        let grow = target - self.scale > 0.06;
        if grow && dpi_same && !self.sizemove.get() && self.boot.elapsed().as_millis() > 1500 {
            let from = self.scale;
            self.scale_anim = Some((from, target, std::time::Instant::now()));
            SetTimer(self.hwnd, TIMER_SCALE, 15, None);
            self.apply_scale(from, false);
        } else {
            if self.scale_anim.take().is_some() {
                KillTimer(self.hwnd, TIMER_SCALE);
            }
            let live = self.sizemove.get();
            self.apply_scale(target, !live);
        }
    }

    /// Поставить масштаб и пересчитать логический размер. `full` — с пересчётом всего (плеер и т. п.),
    /// иначе — только шрифты и картинки (на каждом шаге растягивания/анимации).
    unsafe fn apply_scale(&mut self, sc: f32, full: bool) {
        let mut cr: RECT = std::mem::zeroed();
        GetClientRect(self.hwnd, &mut cr);
        if cr.right <= 0 || cr.bottom <= 0 {
            return;
        }
        let changed = (sc - self.scale).abs() > 0.0001;
        self.scale = sc;
        self.lw = (cr.right as f32 / sc).round() as i32;
        self.lh = (cr.bottom as f32 / sc).round() as i32;
        if changed && full {
            self.rebuild();
        } else if changed {
            self.fonts.delete();
            self.fonts = Fonts::new(self.scale);
            self.texture.clear();
            self.scale_rbx_images();
            self.place_edit();
            self.invalidate();
        } else {
            self.place_edit();
            self.invalidate();
        }
    }

    /// Шаг плавной смены масштаба (~0,22 с, замедление к концу).
    unsafe fn scale_tick(&mut self) {
        let Some((a, b, t0)) = self.scale_anim else {
            KillTimer(self.hwnd, TIMER_SCALE);
            return;
        };
        let t = (t0.elapsed().as_secs_f32() / 0.22).clamp(0.0, 1.0);
        if t >= 1.0 {
            self.scale_anim = None;
            KillTimer(self.hwnd, TIMER_SCALE);
            self.apply_scale(b, true);
            self.texture.clear();
            self.invalidate();
            return;
        }
        let e = 1.0 - (1.0 - t).powi(3);
        let sc = ((a + (b - a) * e) * 100.0).round() / 100.0;
        self.apply_scale(sc, false);
    }

    /// Быстрый вариант во время перетаскивания разделителя: только передвигаем поле ввода, без лишних сообщений.
    unsafe fn place_ai_edit_fast(&self) {
        if self.ai_edit.is_null() {
            return;
        }
        let ir = self.ai_input_rect();
        let eh = self.s(24);
        SetWindowPos(
            self.ai_edit,
            null_mut(),
            ir.left + self.s(12),
            ir.top + (ir.bottom - ir.top - eh) / 2,
            (ir.right - ir.left - self.s(24)).max(10),
            eh,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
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
        ShowWindow(self.edit, if self.tab == TAB_CLICKER && self.click_view == 0 { SW_SHOW } else { SW_HIDE });
        for (i, e) in self.kb_edits.iter().enumerate() {
            if e.is_null() {
                continue;
            }
            if self.tab == TAB_CLICKER && self.click_view == 1 && i < self.kb.len() {
                let mr = self.kb_ms_rect(i);
                let eh = self.s(24);
                SetWindowPos(
                    *e,
                    null_mut(),
                    mr.left + self.s(12),
                    mr.top + (mr.bottom - mr.top - eh) / 2 + self.s(1),
                    mr.right - mr.left - self.s(56),
                    eh,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                SendMessageW(*e, WM_SETFONT, self.fonts.body_b as usize, 1);
                SendMessageW(*e, EM_SETMARGINS, EC_LEFTMARGIN as usize, 0);
                ShowWindow(*e, SW_SHOW);
            } else {
                ShowWindow(*e, SW_HIDE);
            }
        }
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
            // серая подсказка в пустом поле (EM_SETCUEBANNER)
            let hint = wide("Спроси что угодно…");
            SendMessageW(self.ai_edit, 0x1501, 1, hint.as_ptr() as isize);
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
        let vis = self.settings.indicator && !CAPTURE_HIDE.load(Relaxed);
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
            && !self.tab_hidden(TAB_ZOOM as usize)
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

    // ---------- оружие и безопасность ----------
    /// Запомнить настройки колеса и перерисовать круг.
    unsafe fn wg_save(&mut self) {
        let b = |v: bool| if v { "1" } else { "0" };
        self.settings.set_x("wheel", b(weapons::ENABLED.load(Relaxed)));
        self.settings.set_x("wheel_game", b(weapons::ONLY_GAME.load(Relaxed)));
        self.settings.set_x("wheel_swallow", b(weapons::SWALLOW.load(Relaxed)));
        self.settings.set_x("wheel_hud", b(weapons::SHOW_HUD.load(Relaxed)));
        let slots = self.wg_slots().to_string();
        self.settings.set_x("wheel_slots", &slots);
        let icons: Vec<String> = weapons::ICONS.iter().map(|a| a.load(Relaxed).to_string()).collect();
        self.settings.set_x("wheel_icons", &icons.join(","));
        self.save();
        weapons::tick();
        self.hud.update(self.scale);
    }
    /// Прочитать настройки колеса (при запуске).
    fn wg_load(&self) {
        let st = &self.settings;
        let flag = |k: &str, def: bool| match st.x(k) {
            "1" => true,
            "0" => false,
            _ => def,
        };
        // «Оружие» в 2.25 скрыто насовсем (колесо переключения оружия работает не так, как нужно);
        // настройку не поднимаем — код вкладки и колеса оставлен для переработки
        weapons::ENABLED.store(false, Relaxed);
        weapons::ONLY_GAME.store(flag("wheel_game", true), Relaxed);
        weapons::SWALLOW.store(flag("wheel_swallow", true), Relaxed);
        weapons::SHOW_HUD.store(flag("wheel_hud", true), Relaxed);
        if let Ok(n) = st.x("wheel_slots").parse::<u8>() {
            weapons::SLOTS.store(n.clamp(weapons::SLOT_MIN, weapons::SLOT_MAX), Relaxed);
        }
        for (i, v) in st.x("wheel_icons").split(',').enumerate().take(9) {
            if let Ok(k) = v.trim().parse::<u8>() {
                weapons::ICONS[i].store(k.min(weapons::WEAPON_COUNT as u8 - 1), Relaxed);
            }
        }
    }
    /// Перечитать список установленных программ, самые большие — сверху.
    fn reload_apps(&mut self) {
        let mut apps = security::installed_apps();
        apps.sort_by(|a, b| b.size_kb.cmp(&a.size_kb).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
        self.sec_apps = apps;
        self.sec_apps_loaded = true;
        self.sec_apps_scroll = 0;
        self.sec_apps_sel = usize::MAX;
    }
    /// Окно «почему убираем в карантин». true — пользователь согласился.
    unsafe fn ask_quarantine(&self, t: &security::Threat) -> bool {
        let title = format!("«{}» — в карантин?", t.title);
        let mut lines: Vec<String> = vec![format!("Что нашёл: {}", t.where_)];
        if !t.why.is_empty() {
            lines.push(format!("Почему подозрительно: {}", t.why));
        }
        if t.pid != 0 {
            lines.push(format!("Процесс (pid {}) будет остановлен.", t.pid));
        }
        lines.push("Файл или запись автозагрузки уберётся в карантин — запускаться больше не будет.".into());
        lines.push("Всё обратимо: «Вернуть всё» на этой же странице.".into());
        let lr: Vec<&str> = lines.iter().map(|s| s.as_str()).collect();
        ask::confirm(
            self.hwnd,
            self.scale,
            &ask::Params { title: &title, why: "Ничего не удаляется без твоего согласия", lines: &lr, ok_label: "В карантин", cancel_label: "", danger: t.high },
        )
    }
    unsafe fn ask_quarantine_all(&self, all: &[security::Threat]) -> bool {
        let n = all.len() as u64;
        let title = format!("Убрать в карантин {n} {}?", plural(n, "находку", "находки", "находок"));
        let mut lines: Vec<String> = all.iter().take(5).map(|t| format!("• {} — {}", t.title, t.where_)).collect();
        if all.len() > 5 {
            lines.push(format!("… и ещё {}", all.len() - 5));
        }
        lines.push("Процессы остановятся, файлы и записи автозагрузки уйдут в карантин.".into());
        lines.push("Всё обратимо: «Вернуть всё» на этой же странице.".into());
        let lr: Vec<&str> = lines.iter().map(|s| s.as_str()).collect();
        ask::confirm(
            self.hwnd,
            self.scale,
            &ask::Params { title: &title, why: "Только находки высокой уверенности", lines: &lr, ok_label: "Убрать всё", cancel_label: "", danger: true },
        )
    }
    /// Исправление в системных настройках: сначала объясняем, потом Windows спросит «Разрешить?».
    unsafe fn ask_elevated_fix(&self, t: &security::Threat) -> bool {
        let title = format!("Исправить: {}?", t.title);
        let lines_s = [
            format!("Что не так: {}", t.why),
            format!("Где: {}", t.where_),
            "Это системная настройка — менять её может только администратор.".to_string(),
            "После «Разрешить» Windows спросит «Разрешить этому приложению вносить изменения?» — нажми «Да».".to_string(),
            "Ничего, кроме этой одной настройки, не меняется (для hosts сохраняется копия hosts.autoclicker.bak).".to_string(),
        ];
        let lr: Vec<&str> = lines_s.iter().map(|s| s.as_str()).collect();
        ask::confirm(
            self.hwnd,
            self.scale,
            &ask::Params { title: &title, why: "Зачем нужны права администратора", lines: &lr, ok_label: "Разрешить", cancel_label: "", danger: false },
        )
    }

    // ---------- действия ----------
    unsafe fn on_click(&mut self, id: u32) {
        trace(&format!("click {id}"));
        // если фоновая задача (текстура/звук) уже доделалась, но WM_APP_TEX ещё не обработан, —
        // забираем результат сейчас: иначе клик по «Тишина»/«Oof!» молча проглотился бы
        if self.tex_busy && TEX_DONE.lock().map(|d| d.is_some()).unwrap_or(false) {
            self.on_tex_done();
        }
        match id {
            TAB0..=9 | TAB_DISK_ID | TAB_WPN_ID | TAB_SEC_ID | TAB_ASST_ID => {
                self.tab = Self::tab_of(id).unwrap_or(TAB_CLICKER);
                self.click_view = 0;
                if self.tab == TAB_SEC {
                    self.sec_quarantine_n = security::quarantine_count();
                    if self.sec_view == 1 && !self.sec_apps_loaded {
                        self.reload_apps();
                    }
                }
                if self.tab == TAB_DISK {
                    disk::refresh_drives();
                    if !disk::scanned_recently(120) && !disk::scan_busy() && !disk::clean_busy() {
                        disk::start_scan();
                    }
                }
                if self.tab == TAB_REC {
                    self.rec_refresh(false);
                    self.rec_sel.retain(|p| p.exists());
                } else if player::playing() {
                    player::send(player::Cmd::Pause);
                }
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
                    self.cap_target = 0;
                }
            }
            KB_VIEW => {
                self.click_view = 1;
                self.kb_msg.clear();
                self.place_edit();
            }
            AFK_VIEW => {
                self.click_view = 2;
                self.place_edit();
            }
            MAC_VIEW => {
                self.click_view = 3;
                self.place_edit();
            }
            MAC_REC => {
                if macrorec::recording() {
                    macrorec::stop_record();
                    let s = macrorec::to_setting();
                    self.settings.set_x("macro", &s);
                } else {
                    macrorec::start_record();
                }
            }
            MAC_PLAY => {
                if macrorec::count() > 0 || macrorec::playing() {
                    macrorec::toggle_play();
                }
            }
            MAC_CLR => {
                macrorec::clear();
                self.settings.set_x("macro", "");
            }
            AFK_DELAY0..=525 => {
                let v = AFK_DELAYS[(id - AFK_DELAY0) as usize];
                let s = if v == 0 { String::new() } else { v.to_string() };
                self.settings.set_x("afk_delay", &s);
                self.save();
            }
            AFK_SCREEN => {
                let on = self.settings.x("afk_screen") != "0";
                self.settings.set_x("afk_screen", if on { "0" } else { "" });
                self.save();
                // если автокликер прямо сейчас включён — сразу включить/выключить «гашение»
                if self.afk_run_seen {
                    clicker::keep_awake(on);
                }
            }
            AFK_TOGGLE => {
                SHARED.trigger.store(TRIGGER_TOGGLE, Relaxed);
            }
            KB_BACK => {
                self.click_view = 0;
                if self.capturing {
                    self.stop_capture();
                }
                self.place_edit();
            }
            KB_ON => {
                let on = !keyclick::ON.load(Relaxed);
                keyclick::ON.store(on, Relaxed);
                self.settings.set_x("kb_on", if on { "1" } else { "" });
                self.kb_msg.clear();
                self.save();
            }
            KB_TRIG0 => {
                keyclick::TRIGGER.store(0, Relaxed);
                self.settings.set_x("kb_trig", "");
                self.kb_msg.clear();
            }
            511 => {
                keyclick::TRIGGER.store(2, Relaxed);
                self.settings.set_x("kb_trig", "2");
                self.kb_msg = "✓ Держишь ПКМ — работают все клавиши из списка (ПКМ при этом прицеливается как обычно)".into();
            }
            512 => {
                if self.capturing && self.cap_target == 20 {
                    self.stop_capture();
                } else {
                    if self.capturing {
                        self.stop_capture();
                    }
                    self.kb_msg.clear();
                    self.start_capture();
                    self.cap_target = 20;
                }
            }
            515 | 516 => {
                let g = (id - KB_GRP0) as u8;
                keyclick::GROUP.store(g, Relaxed);
                self.settings.set_x("kb_group", if g == 1 { "1" } else { "" });
            }
            KB_ADD => {
                if self.kb.len() < keyclick::MAX {
                    self.kb.push(keyclick::Bind::new());
                    self.kb_apply(true);
                    self.kb_capture(self.kb.len() - 1);
                }
            }
            KB_KEY0..=KB_KEY_END => {
                let i = (id - KB_KEY0) as usize;
                if i < self.kb.len() {
                    if self.capturing && self.cap_target == 10 + i as u8 {
                        self.stop_capture();
                    } else {
                        self.kb_capture(i);
                    }
                }
            }
            KB_BTN0..=KB_BTN_END => {
                let i = ((id - KB_BTN0) / 3) as usize;
                if i < self.kb.len() {
                    let act = KB_ACTS[((id - KB_BTN0) % 3) as usize];
                    if act == keyclick::KEY && keyclick::is_mouse(self.kb[i].vk) {
                        self.kb_msg = "Кнопку мыши повторять как клавишу нельзя — для неё только ЛКМ / ПКМ".into();
                    } else {
                        self.kb[i].button = act;
                        self.kb_msg.clear();
                        self.kb_apply(false);
                    }
                }
            }
            KB_DEL0..=KB_DEL_END => {
                let i = (id - KB_DEL0) as usize;
                if i < self.kb.len() {
                    if self.capturing {
                        self.stop_capture();
                    }
                    self.kb.remove(i);
                    self.kb_msg.clear();
                    self.kb_apply(true);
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
            TURBO => {
                SHARED.turbo.fetch_xor(true, Relaxed);
            }
            WBTN0 => {
                ShowWindow(self.hwnd, SW_MINIMIZE);
                return;
            }
            WMAXB => {
                ShowWindow(self.hwnd, if IsZoomed(self.hwnd) != 0 { SW_RESTORE } else { SW_MAXIMIZE });
                return;
            }
            WCLOSEB => {
                PostMessageW(self.hwnd, WM_SYSCOMMAND, SC_CLOSE as usize, 0);
                return;
            }
            THEME => {
                self.settings.dark = !self.settings.dark;
                self.apply_theme();
            }
            SET_UPDATE => {
                if update::downloading() {
                    return; // качается — второе нажатие ничего не даёт
                }
                if self.ticks < self.upd_armed {
                    self.upd_armed = 0;
                    update::start_apply(self.hwnd as isize);
                } else {
                    self.upd_armed = self.ticks + 50; // 5 секунд на «Точно?»
                }
                self.invalidate();
                return;
            }
            SETBTN | SET_BACK => {
                if self.tab == TAB_SET {
                    self.tab = if self.tab_hidden(self.set_prev as usize) { TAB_CLICKER } else { self.set_prev };
                } else {
                    self.set_prev = if (self.tab as usize) < TAB_NAMES.len() { self.tab } else { TAB_CLICKER };
                    self.tab = TAB_SET;
                    if self.capturing {
                        self.stop_capture();
                    }
                    if player::playing() {
                        player::send(player::Cmd::Pause);
                    }
                }
                self.place_edit();
                self.invalidate();
                return;
            }
            SET_TAB0..=681 => {
                let t = (id - SET_TAB0) as usize + 1;
                let hide = !self.tab_hidden(t);
                self.set_tab_hidden(t, hide);
            }
            SET_ALL => {
                self.settings.set_x("hide_tabs", "");
                self.on_tabs_changed();
            }
            SET_THEME0..=687 => {
                let dark = id == SET_THEME0 + 1;
                if self.settings.dark != dark {
                    self.settings.dark = dark;
                    self.apply_theme();
                }
            }
            REC_SETS => {
                if self.capturing {
                    self.stop_capture();
                }
                disk::refresh_drives();
                self.rec_view = 3;
            }
            REC_SET_BACK => {
                if self.capturing {
                    self.stop_capture();
                }
                self.rec_view = 0;
                self.rec_refresh(false);
            }
            REC_DRV0..=744 => {
                if let Some(d) = disk::drives().get((id - REC_DRV0) as usize).cloned() {
                    self.rec_pick_drive(d.letter);
                }
            }
            REC_RESET => self.rec_reset_dir(),
            DSK_CAT0..=710 => {
                let i = (id - DSK_CAT0) as usize;
                self.dsk_sel[i] = !self.dsk_sel[i];
                let v: String = self.dsk_sel.iter().map(|&b| if b { '1' } else { '0' }).collect();
                self.settings.set_x("dsk_sel", &v);
            }
            DSK_CLEAN => {
                if !disk::clean_busy() {
                    if !self.dsk_sel.iter().any(|&b| b) {
                        self.dsk_msg = "Отметь галочками, что почистить.".into();
                    } else {
                        self.dsk_msg.clear();
                        self.dsk_confirm = None;
                        // сначала объясняем, зачем права администратора, — и только потом Windows спросит «Разрешить?»
                        let mut elevate = false;
                        if disk::clean_needs_admin(&self.dsk_sel) {
                            let mut lines: Vec<String> = Vec::new();
                            let adm: Vec<&str> = (0..10).filter(|&c| self.dsk_sel[c] && disk::CAT_ADMIN[c]).map(|c| disk::CAT_NAMES[c]).collect();
                            if !adm.is_empty() {
                                lines.push(format!("Эти пункты лежат в папках Windows: {}.", adm.join(", ")));
                            } else {
                                lines.push("Часть временных файлов и отчётов об ошибках лежит в общих папках Windows.".into());
                            }
                            lines.push("Удаляется только мусор: временные файлы, кэш и скачанные обновления. Личные файлы не трогаются.".into());
                            lines.push("После «Разрешить» Windows покажет своё окно «Разрешить этому приложению вносить изменения?» — там нажми «Да».".into());
                            lines.push("«Без прав» — почищу только то, что можно без администратора.".into());
                            let lr: Vec<&str> = lines.iter().map(|s| s.as_str()).collect();
                            elevate = ask::confirm(
                                self.hwnd,
                                self.scale,
                                &ask::Params {
                                    title: "Нужны права администратора",
                                    why: "Зачем: чистить системные папки Windows может только администратор",
                                    lines: &lr,
                                    ok_label: "Разрешить",
                                    cancel_label: "Без прав",
                                    danger: false,
                                },
                            );
                        }
                        disk::start_clean(self.dsk_sel, self.hwnd as isize, elevate);
                    }
                }
            }
            DSK_APPS => {
                // удалять программы теперь можно прямо здесь: «Безопасность → Программы»
                self.sec_view = 1;
                self.sec_msg.clear();
                self.on_click(TAB_SEC_ID);
                return;
            }
            DSK_DRV0..=733 => {
                if let Some(d) = disk::drives().get((id - DSK_DRV0) as usize) {
                    open_url(&format!("{}:\\", d.letter));
                }
            }
            DSK_OPEN0..=718 => {
                if let Some(b) = disk::big().get((id - DSK_OPEN0) as usize) {
                    open_url(&b.path.to_string_lossy());
                }
            }
            DSK_MOVE0..=727 => {
                let big = disk::big();
                let other = disk::other_drive(disk::system_letter());
                if let (Some(b), Some(d)) = (big.get((id - DSK_MOVE0) as usize), other) {
                    if let Some(kf) = b.kf {
                        if disk::move_busy() {
                            self.dsk_msg = "Уже переношу — подожди, пока закончится.".into();
                        } else if kf == disk::KF_VIDEOS && (rec::recording() || rec::replay_saving()) {
                            self.dsk_msg = "Не сейчас: идёт запись в «Видео». Останови её и нажми ещё раз.".into();
                        } else if self.dsk_confirm.as_ref() == Some(&b.path) {
                            self.dsk_confirm = None;
                            self.dsk_msg.clear();
                            let dst = disk::move_target(d.letter, &b.path);
                            disk::start_move(b.name.clone(), b.path.clone(), dst, Some(kf), false);
                        } else {
                            self.dsk_confirm = Some(b.path.clone());
                            self.dsk_msg = format!(
                                "«{}» ({}) переедет в {} — и Windows будет класть новые файлы туда. Нажми ещё раз, чтобы начать.",
                                b.name,
                                disk::size_text(b.size),
                                disk::move_target(d.letter, &b.path).display()
                            );
                        }
                    }
                }
            }
            REC_RPL_ON => {
                let on = !self.settings.xon("rpl");
                self.settings.set_x("rpl", if on { "1" } else { "" });
                let k3 = keys::name(self.rec_vk(2));
                self.rec_msg = if on {
                    format!(
                        "✓ Повтор включён: держу последние {} с игры, {k3} — сохранить их в ролик (прямо в игре).",
                        self.replay_secs()
                    )
                } else {
                    rec::replay_stop();
                    "Повтор выключен.".into()
                };
                self.replay_tick();
            }
            REC_RPL_LEN0..=644 => {
                let v = RPL_LENS[(id - REC_RPL_LEN0) as usize];
                self.settings.set_x("rpl_s", &v.to_string());
                rec::replay_set_secs(v);
            }
            REC_RPL_HK => {
                if self.capturing && self.cap_target == 3 {
                    self.stop_capture();
                } else {
                    if self.capturing {
                        self.stop_capture();
                    }
                    self.start_capture();
                    self.cap_target = 3;
                }
            }
            REC_RPL_SAVE => self.replay_save_now(),
            REC_SHARE0..=655 => {
                if let Some(p) = self.rec_files.get(self.rec_scroll_vis() + (id - REC_SHARE0) as usize).cloned() {
                    self.sh_path = Some(p);
                    self.sh_msg.clear();
                    self.rec_view = 2;
                }
            }
            SH_BACK => {
                self.rec_view = 0;
                self.rec_refresh(false);
            }
            SH_T0..=666 => {
                if let Some(p) = self.sh_path.clone() {
                    self.share_to((id - SH_T0) as usize, &p);
                }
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
            AI_MIC => {
                voice::toggle();
                self.invalidate();
                return;
            }
            AI_Q0..=287 => {
                let q = AI_QUESTIONS[(id - AI_Q0) as usize].1;
                self.ai_send(Some(q));
                return;
            }
            AI_CODETGL0..=939 => {
                if let Some(h) = self.code_hits.borrow().iter().find(|h| h.id == id).cloned() {
                    let key = (h.mkey, h.run);
                    {
                        let mut o = self.ai_code_open.borrow_mut();
                        if !o.remove(&key) {
                            o.insert(key);
                        }
                    }
                    self.ai_code_stamp.set(self.ai_code_stamp.get().wrapping_add(1));
                    self.invalidate();
                }
            }
            AI_CODECOPY0..=979 => {
                if let Some(h) = self.code_hits.borrow().iter().find(|h| h.id == id).cloned() {
                    let ok = share::copy_text(self.hwnd as isize, &h.body);
                    if let Ok(mut c) = ai::CHAT.lock() {
                        c.push(ai::Msg {
                            role: ai::Role::Note,
                            text: if ok { "✓ Код скопирован в буфер обмена".to_string() } else { "Не вышло скопировать — буфер обмена занят".into() },
                        });
                    }
                }
            }
            AI_PCOPY => {
                if let Some((_, code)) = self.ai_last_code_full() {
                    let ok = share::copy_text(self.hwnd as isize, &code);
                    if let Ok(mut c) = ai::CHAT.lock() {
                        c.push(ai::Msg {
                            role: ai::Role::Note,
                            text: if ok { "✓ Код скопирован в буфер обмена".to_string() } else { "Не вышло скопировать — буфер обмена занят".into() },
                        });
                    }
                }
            }
            AI_OPENB => {
                if let Some((lang, code)) = self.ai_last_code_full() {
                    let ext = if lang == "svg" || code.trim_start().to_lowercase().starts_with("<svg") { "svg" } else { "html" };
                    let p = std::env::temp_dir().join(format!("autoclicker-preview.{ext}"));
                    match std::fs::write(&p, &code) {
                        Ok(_) => {
                            if !open_url(&p.to_string_lossy()) {
                                if let Ok(mut c) = ai::CHAT.lock() {
                                    c.push(ai::Msg { role: ai::Role::Note, text: "Не вышло открыть браузер — открой превью в самой панели или поставь браузер по умолчанию".to_string() });
                                }
                            }
                        }
                        Err(e) => {
                            if let Ok(mut c) = ai::CHAT.lock() {
                                c.push(ai::Msg { role: ai::Role::Note, text: format!("Не вышло открыть в браузере: {e}") });
                            }
                        }
                    }
                }
            }
            AI_SPLIT => {} // тянется по WM_LBUTTONDOWN/WM_MOUSEMOVE/WM_LBUTTONUP
            AI_GHPASTE => {
                match share::clipboard_text(self.hwnd as isize) {
                    Some(t) if looks_github_token(&t) => {
                        self.settings.ai_github = t.trim().to_string();
                        self.save();
                        ai::push(ai::Role::Note, "✓ GitHub-токен сохранён (только на этом ПК). ИИ сможет читать репозитории, issues и PR.");
                    }
                    _ => {
                        ai::push(ai::Role::Note, "⚠ В буфере не похоже на GitHub-токен. Скопируй его (github.com → Settings → Developer settings → Personal access tokens) и нажми «Вставить токен» ещё раз.");
                    }
                }
            }
            AI_GHCLEAR => {
                self.settings.ai_github.clear();
                self.save();
                ai::push(ai::Role::Note, "GitHub отключён — ИИ больше не ходит в репозитории.");
            }
            AI_COPY => {
                if let Some(code) = self.ai_last_code() {
                    let ok = share::copy_text(self.hwnd as isize, &code);
                    if let Ok(mut c) = ai::CHAT.lock() {
                        c.push(ai::Msg {
                            role: ai::Role::Note,
                            text: if ok { "✓ Код скопирован в буфер обмена".to_string() } else { "Не вышло скопировать — буфер обмена занят".into() },
                        });
                    }
                }
            }
            AI_FULL => {
                self.ai_full = !self.ai_full;
                self.place_edit(); // нативное поле ввода ИИ едет вместе с каркасом
            }
            AI_CLEAR => {
                ai::clear();
                montage::hide_live();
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
            FPS_TEST => self.fps_test_toggle(),
            BFPS => {
                self.settings.fps_cap = !self.settings.fps_cap;
                self.apply_fps_cap(true);
            }
            BGM => {
                let on = !self.settings.game_mode;
                self.set_game_mode(on);
            }
            XCUR => self.toggle_cursor(),
            ASST_EN => {
                let off = self.settings.x("asst_off") == "1";
                self.settings.set_x("asst_off", if off { "" } else { "1" });
                self.save();
                self.invalidate();
            }
            ASST_SKIN => {
                let on = self.settings.x("asst_skin") != "0"; // по умолчанию включён
                self.settings.set_x("asst_skin", if on { "0" } else { "" });
                self.save();
                self.invalidate();
            }
            ASST_SZ0..=983 => {
                self.settings.set_x("asst_size", &(id - ASST_SZ0).to_string());
                self.save();
                self.invalidate();
            }
            ASST_COR0..=987 => {
                self.settings.set_x("asst_corner", &(id - ASST_COR0).to_string());
                self.save();
                self.invalidate();
            }
            ASST_HIDE => {
                let cur = self.settings.x("asst_rec") == "1"; // по умолчанию оставляем в записи
                self.settings.set_x("asst_rec", if cur { "0" } else { "1" });
                self.save();
                self.invalidate();
            }
            ASST_SHOT => {
                let cur = self.settings.x("asst_shot") == "1"; // по умолчанию оставляем на скриншоте
                self.settings.set_x("asst_shot", if cur { "0" } else { "1" });
                self.save();
                self.invalidate();
            }
            ASST_BUBBLE => {
                let cur = self.settings.x("asst_bubble") != "0"; // по умолчанию облачко включено
                self.settings.set_x("asst_bubble", if cur { "0" } else { "" });
                self.save();
                self.invalidate();
            }
            ASST_FX => {
                let cur = self.settings.x("asst_fx") != "0";
                self.settings.set_x("asst_fx", if cur { "0" } else { "" });
                self.save();
                self.invalidate();
            }
            ASST_KILL => {
                let cur = self.settings.x("asst_kill") == "1";
                self.settings.set_x("asst_kill", if cur { "" } else { "1" });
                self.save();
                self.invalidate();
            }
            ASST_KRESET => {
                self.settings.set_x("asst_kills", "0");
                self.save();
                self.invalidate();
            }
            ASST_A0..=1000 => {
                self.settings.set_x("asst_alpha", &(id - ASST_A0).to_string());
                self.save();
                self.invalidate();
            }
            ASST_SAY => {
                let phrases = ["Привет! Я на месте.", "Что сегодня стримим?", "Погнали!", "Я тут приглядываю.", "Летим!", "Не мешай, я считаю.", "Готов?"];
                let p = phrases[(self.ticks as usize) % phrases.len()];
                self.assistant.set_line(p);
                self.invalidate();
            }
            GFXALL => {
                let on = self.settings.x("gfx_all") == "1";
                self.settings.set_x("gfx_all", if on { "" } else { "1" });
                self.save();
                self.invalidate();
            }
            GFXSMART => {
                self.tab = TAB_SMART;
                self.click_view = 0;
                self.invalidate();
            }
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
            UIOPEN => {
                self.gfx_view = 2;
                self.ui_msg.clear();
                self.tint_msg.clear();
                self.load_ui_fonts();
            }
            UIFONT0..=367 => {
                self.font_click((id - UIFONT0) as usize);
            }
            UITINT0..=377 => {
                self.tint_click((id - UITINT0) as usize);
            }
            UITR0..=383 => {
                let v = (id - UITR0) as usize;
                self.settings.set_x("ui_transp", if v == 0 { "" } else { ["", "1", "2", "3"][v] });
                self.gbs_msg = self.sync_gbs();
            }
            UITS0..=387 => {
                let v = (id - UITS0) as usize;
                self.settings.set_x("ui_text", if v == 0 { "" } else { ["", "1", "2", "3"][v] });
                self.gbs_msg = self.sync_gbs();
            }
            UISKY => {
                // своё фото — небом: страница текстур, цель «Небо», сразу выбор файла
                self.gfx_view = 1;
                self.tex_target = "sky";
                self.tex_msg.clear();
                self.tex_rescan();
                self.tex_click(7);
            }
            UICUR => {
                self.tab = TAB_XHAIR;
                self.xh_msg = "Выбери прицел или «Картинка…» (своё фото), потом «Курсором в Roblox» — и он станет курсором в игре.".into();
                self.place_edit();
            }
            UIAUTORS => {
                let on = self.settings.x("autors") == "0";
                self.settings.set_x("autors", if on { "" } else { "0" });
                if !on {
                    self.auto_rs = 0;
                }
            }
            UITHEME => {
                open_url("https://www.roblox.com/my/account#!/info");
                self.ui_msg = "Открыл настройки аккаунта Roblox: там «Тема» — тёмная, светлая или как в Windows. Это бесплатно и официально.".into();
            }
            RMOTION => {
                let on = !self.settings.xon("motion");
                self.settings.set_x("motion", if on { "1" } else { "" });
                let m = self.sync_gbs();
                self.gfx_note(m);
            }
            // настройки самого Roblox (как в его меню «Настройки»): пишутся в его файл настроек
            RFULL | RSTATS | RBADGE | RPLIST | RCHAT => {
                let (key, what) = match id {
                    RFULL => ("rfull", "Roblox сразу открывается во весь экран"),
                    RSTATS => ("pstats", "Счётчик Roblox сверху: FPS, пинг, память, процессор и видеокарта (как «Статистика» в его меню)"),
                    RBADGE => ("nobadge", "Без всплывающих окошек «Получена награда» посреди боя"),
                    RPLIST => ("noplist", "Таблица игроков Roblox справа сверху скрыта (открыть — Tab)"),
                    _ => ("nochat", "Чат при входе в игру свёрнут (открыть — «/» или кнопка чата)"),
                };
                let on = !self.settings.xon(key);
                self.settings.set_x(key, if on { "1" } else { "" });
                let m = self.sync_gbs();
                self.gfx_note(if on { format!("{what}. {m}") } else { format!("Как было в Roblox. {m}") });
            }
            RANIM => {
                if self.settings.xon("anim") {
                    boost::anim_restore(self.settings.x("anim_prev"));
                    self.settings.set_x("anim", "");
                    self.settings.set_x("anim_prev", "");
                    self.gfx_note("Анимации и прозрачность окон Windows — как было.".into());
                } else {
                    let prev = boost::anim_off();
                    if prev.is_empty() {
                        self.gfx_note("Windows не дала поменять анимации окон.".into());
                    } else {
                        self.settings.set_x("anim", "1");
                        self.settings.set_x("anim_prev", &prev);
                        self.gfx_note("✓ Окна Windows без анимаций и прозрачности: Alt+Tab в игру и обратно, сворачивание — сразу. Работает уже сейчас.".into());
                    }
                }
            }
            RSTICKY => {
                if self.settings.xon("sticky") {
                    boost::sticky_restore(self.settings.x("sticky_prev"));
                    self.settings.set_x("sticky", "");
                    self.settings.set_x("sticky_prev", "");
                    self.gfx_note("Залипание клавиш по Shift ×5 — как было в Windows.".into());
                } else {
                    let prev = boost::sticky_off();
                    if prev.is_empty() {
                        self.gfx_note("Windows не дала поменять залипание клавиш.".into());
                    } else {
                        self.settings.set_x("sticky", "1");
                        self.settings.set_x("sticky_prev", &prev);
                        self.gfx_note(
                            "✓ Shift ×5, долгий правый Shift и NumLock больше не выкидывают окно «Залипание клавиш» посреди игры. Работает сразу.".into(),
                        );
                    }
                }
            }
            RWINKEY => {
                let on = !self.settings.xon("nowin");
                self.settings.set_x("nowin", if on { "1" } else { "" });
                keyclick::NO_WIN.store(on, Relaxed);
                self.gfx_note(if on {
                    "✓ Кнопка Win не открывает «Пуск» и не сворачивает игру — только пока окно игры впереди. В остальных окнах работает как обычно.".into()
                } else {
                    "Кнопка Win — как обычно.".into()
                });
            }
            RWINOPT => {
                if self.settings.xon("winopt") {
                    boost::win_opt_restore(self.settings.x("winopt_prev"));
                    self.settings.set_x("winopt", "");
                    self.settings.set_x("winopt_prev", "");
                    self.gfx_note("Оптимизация оконных игр — как было.".into());
                } else {
                    let prev = boost::win_opt_on();
                    self.settings.set_x("winopt", "1");
                    self.settings.set_x("winopt_prev", &prev);
                    self.gfx_note("✓ Оптимизация оконных игр Windows включена — меньше задержка в окне и без рамки. Перезапусти Roblox.".into());
                }
            }
            RFSO => {
                let on = !self.settings.xon("fso");
                let n = boost::set_fso_off(on, &game::roblox_exes(self.game.roblox_exe.as_deref()));
                self.settings.set_x("fso", if on { "1" } else { "" });
                self.gfx_note(if !on {
                    "«Оптимизация во весь экран» для Roblox — снова как в Windows.".into()
                } else if n > 0 {
                    "✓ Для Roblox выключена «оптимизация во весь экран» (как в Свойствах → Совместимость). Лучше вместе с «Настоящий полный экран». Перезапусти Roblox.".into()
                } else {
                    "Roblox не найден на этом ПК — поставлю, когда он появится.".into()
                });
            }
            RMOUSE => {
                if self.settings.xon("mouse") {
                    boost::mouse_restore(self.settings.x("mouse_prev"));
                    self.settings.set_x("mouse", "");
                    self.settings.set_x("mouse_prev", "");
                    self.gfx_note("Мышь — как было (повышенная точность указателя Windows вернулась).".into());
                } else {
                    let prev = boost::mouse_precise_on();
                    if prev.is_empty() {
                        self.gfx_note("Windows не дала поменять настройку мыши.".into());
                    } else {
                        self.settings.set_x("mouse", "1");
                        self.settings.set_x("mouse_prev", &prev);
                        self.rbx_status = "✓ Мышь без ускорения: одинаковое движение — одинаковый поворот, прицел точнее. Работает сразу.".into();
                    }
                }
            }
            TEXTRY => {
                self.tex_msg = if boost::roblox_running() {
                    "Сначала закрой Roblox полностью (или красная кнопка «Перезапустить Roblox» на «Графике»), потом нажми «Проверить» ещё раз — открытый Roblox держит старые текстуры.".into()
                } else {
                    launch_test_place();
                    "Открываю Crossroads. Смотри: небо — твоё (если меняли), шипы на верхушках блоков и пластик — твой узор, при прыжке и смерти — твой звук.".into()
                };
            }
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
            SND0..=SND_END => {
                let k = (id - SND0) as usize;
                self.snd_click(k / 4, k % 4);
                self.invalidate();
                return;
            }
            TEXCOL0..=TEXCOL_END => {
                self.texcol_click((id - TEXCOL0) as usize);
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
            MONCT => {
                let on = !boost::cleartype().unwrap_or(false);
                match boost::set_cleartype(on) {
                    Ok(()) => self.gfx_note(if on {
                        "✓ Текст чётче (ClearType) — включён для всей Windows: буквы на мониторе выглядят резче. Отключить — той же кнопкой.".to_string()
                    } else {
                        "Обычное сглаживание шрифтов возвращено. Кнопкой включается обратно.".to_string()
                    }),
                    Err(e) => self.gfx_note(format!("ClearType не переключился: {e}.")),
                }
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
                if self.auto_rs != 0 {
                    self.auto_rs = 0;
                    let m = "Ок, не перезапускаю. Новое Roblox покажет, когда сам перезапустишь его.".to_string();
                    match self.gfx_view {
                        1 => self.tex_msg = m,
                        2 => self.ui_msg = m,
                        _ => self.gfx_note(m),
                    }
                    self.invalidate();
                    return;
                }
                self.on_restart();
                self.invalidate();
                return;
            }
            BPRIO => self.settings.boost_prio = !self.settings.boost_prio,
            BBG => self.settings.boost_bg = !self.settings.boost_bg,
            BPOWER => self.settings.boost_power = !self.settings.boost_power,
            BMIN => self.settings.boost_min = !self.settings.boost_min,
            BTRIM => {
                self.settings.boost_trim = !self.settings.boost_trim;
                if self.settings.boost_trim {
                    self.boost_msg = "✓ Фоновым программам освобождать память — сразу, при входе в игру.".into();
                } else {
                    self.boost_msg = "Освобождаем память только при нехватке, как раньше.".into();
                }
                self.run_boost();
            }
            BVFX => {
                let on = self.settings.x("vfx") == "1";
                if !on {
                    match boost::vfx_best_performance_on() {
                        Some(prev) => {
                            self.settings.set_x("vfx", "1");
                            self.settings.set_x("vfx_prev", &prev);
                            self.boost_msg = "✓ Визуальные эффекты Windows — «наилучшая производительность». Полностью применится после перезахода в Windows.".into();
                        }
                        None => {
                            self.boost_msg = "Windows не дала сменить визуальные эффекты.".into();
                        }
                    }
                } else {
                    let prev = self.settings.x("vfx_prev");
                    boost::vfx_restore(if prev.is_empty() { "-" } else { &prev });
                    self.settings.set_x("vfx", "0");
                    self.boost_msg = "✓ Вернул визуальные эффекты Windows как было.".into();
                }
                self.save();
                self.invalidate();
            }
            MEMNOW => {
                let pid = if self.game.pid != 0 { self.game.pid } else { 0 };
                let n = boost::trim_background(pid);
                self.boost_msg = if n > 0 {
                    format!("✓ Освободил неиспользуемую память у {n} {}.", plural(n as u64, "программы", "программ", "программ"))
                } else {
                    "Тяжёлые фоновые программы не найдены — память и так свободна.".into()
                };
                self.invalidate();
            }
            HIDCUR => {
                let v = !filter::HIDDEN_CURSOR_ONLY.load(Relaxed);
                filter::HIDDEN_CURSOR_ONLY.store(v, Relaxed);
            }
            STAMP => {
                SHARED.running.fetch_xor(true, Relaxed);
            }
            // ---------- вкладка «Оружие» ----------
            WG_EN => {
                let on = !weapons::ENABLED.load(Relaxed);
                weapons::ENABLED.store(on, Relaxed);
                if on {
                    weapons::SELECTED.store(0, Relaxed);
                }
                self.wg_save();
            }
            WG_GAME => {
                weapons::ONLY_GAME.fetch_xor(true, Relaxed);
                self.wg_save();
            }
            WG_SWALLOW => {
                weapons::SWALLOW.fetch_xor(true, Relaxed);
                self.wg_save();
            }
            WG_HUD => {
                weapons::SHOW_HUD.fetch_xor(true, Relaxed);
                self.wg_save();
            }
            WG_MINUS | WG_PLUS => {
                let cur = self.wg_slots();
                let n = if id == WG_PLUS { (cur + 1).min(weapons::SLOT_MAX) } else { cur.saturating_sub(1).max(weapons::SLOT_MIN) };
                weapons::SLOTS.store(n, Relaxed);
                if weapons::SELECTED.load(Relaxed) >= n {
                    weapons::SELECTED.store(0, Relaxed);
                }
                self.wg_save();
            }
            WG_SLOT0..=WG_SLOT_END => {
                // клик по ячейке: выбрать её и сменить значок оружия по кругу
                let i = (id - WG_SLOT0) as usize;
                if i < self.wg_slots() as usize {
                    if weapons::SELECTED.load(Relaxed) as usize == i {
                        let next = (weapons::ICONS[i].load(Relaxed) as usize + 1) % weapons::WEAPON_COUNT;
                        weapons::ICONS[i].store(next as u8, Relaxed);
                    } else {
                        weapons::select(i as u8);
                    }
                    self.wg_save();
                }
            }
            // ---------- вкладка «Безопасность» ----------
            SEC_VIEW0..=781 => {
                self.sec_view = (id - SEC_VIEW0) as u8;
                self.sec_msg.clear();
                if self.sec_view == 1 && !self.sec_apps_loaded {
                    self.reload_apps();
                }
            }
            SEC_SCAN => {
                if !self.sec_scanning {
                    self.sec_scanning = true;
                    self.sec_threats.clear();
                    self.sec_msg.clear();
                    let h = self.hwnd as isize;
                    std::thread::spawn(move || {
                        let found = security::scan_all();
                        if let Ok(mut g) = SCAN_RES.lock() {
                            *g = Some(found);
                        }
                        unsafe { PostMessageW(h as HWND, WM_APP_SCAN, 0, 0) };
                    });
                }
            }
            SEC_AI => {
                let preset = if self.sec_threats.is_empty() {
                    "Встроенная проверка безопасности на этом ПК ничего не нашла. Дай 5–6 практических советов, что ещё стоит проверить, чтобы точно словить скрытый майнер, и как понять, не работает ли он уже у меня.".to_string()
                } else {
                    let mut p = String::from("Встроенная проверка безопасности нашла подозрительные элементы (опасных — среди них с пометкой high):\n");
                    for (i, t) in self.sec_threats.iter().take(10).enumerate() {
                        p.push_str(&format!("{}) {} — где: {} — почему: {}\n", i + 1, t.title, t.where_, t.why));
                    }
                    p.push_str("Разбери каждый: что это на самом деле, можно ли убирать в карантин, и как убедиться, что после чистки майнер не вернётся.");
                    p
                };
                self.tab = TAB_AI;
                self.ai_view = 0;
                self.place_edit();
                self.ai_send(Some(&preset));
                self.invalidate();
            }
            SEC_DEFENDER => {
                if !security::DEFENDER_BUSY.load(Relaxed) {
                    let lines = [
                        "Встроенный антивирус Windows быстро проверит память, автозагрузку и системные папки.",
                        "Это займёт 2–10 минут; программой можно пользоваться дальше.",
                        "Если что-то найдёт — Защитник сам покажет уведомление и уберёт угрозу.",
                        "Прав администратора не нужно.",
                    ];
                    let ok = ask::confirm(
                        self.hwnd,
                        self.scale,
                        &ask::Params {
                            title: "Проверить Защитником Windows?",
                            why: "Вторая проверка — по базам Microsoft, в дополнение к нашей",
                            lines: &lines,
                            ok_label: "Проверить",
                            cancel_label: "", danger: false,
                        },
                    );
                    if ok {
                        self.sec_msg = "Защитник Windows проверяет… можно заниматься своими делами.".into();
                        let h = self.hwnd as isize;
                        security::DEFENDER_BUSY.store(true, Relaxed);
                        std::thread::spawn(move || {
                            let r = security::defender_quick_scan();
                            if let Ok(mut g) = DEFENDER_RES.lock() {
                                *g = Some(r);
                            }
                            unsafe { PostMessageW(h as HWND, WM_APP_SCAN, 1, 0) };
                        });
                    }
                }
            }
            SEC_DEL0..=SEC_DEL_END => {
                let i = (id - SEC_DEL0) as usize;
                if i < self.sec_threats.len().min(SEC_ROWS) {
                    let t = self.sec_threats[i].clone();
                    match &t.act {
                        security::Act::Info(advice) => self.sec_msg = advice.clone(),
                        security::Act::Elevated(script) => {
                            if self.ask_elevated_fix(&t) {
                                // Windows спросит «Разрешить?» — ждём в фоне, окно не зависает
                                self.sec_msg = "Жду разрешения Windows… (в её окне нажми «Да»)".into();
                                let (h, script, key) = (self.hwnd as isize, script.clone(), (t.title.clone(), t.where_.clone()));
                                std::thread::spawn(move || {
                                    let r = disk::run_elevated(&script, h);
                                    if let Ok(mut g) = FIX_RES.lock() {
                                        *g = Some((key, r));
                                    }
                                    unsafe { PostMessageW(h as HWND, WM_APP_SCAN, 2, 0) };
                                });
                            }
                        }
                        _ => {
                            if self.ask_quarantine(&t) {
                                match security::quarantine(&t) {
                                    Ok(msg) => {
                                        self.sec_msg = if msg.is_empty() { format!("✓ Убрал: {}", t.title) } else { msg };
                                        self.sec_threats.remove(i);
                                    }
                                    Err(e) => self.sec_msg = format!("Не убралось: {e}"),
                                }
                                self.sec_quarantine_n = security::quarantine_count();
                            }
                        }
                    }
                }
            }
            SEC_DELALL => {
                let all: Vec<security::Threat> = self
                    .sec_threats
                    .iter()
                    .filter(|t| t.high && !matches!(t.act, security::Act::Info(_) | security::Act::Elevated(_)))
                    .cloned()
                    .collect();
                if all.is_empty() {
                    self.sec_msg = "Опасное здесь чинится по одному — нажми «Исправить» у строки (нужны права администратора).".into();
                } else if self.ask_quarantine_all(&all) {
                    let (mut ok_n, mut fail) = (0, 0);
                    for t in &all {
                        match security::quarantine(t) {
                            Ok(_) => {
                                ok_n += 1;
                                self.sec_threats.retain(|x| !(x.title == t.title && x.where_ == t.where_));
                            }
                            Err(_) => fail += 1,
                        }
                    }
                    self.sec_quarantine_n = security::quarantine_count();
                    self.sec_msg = if fail == 0 { format!("✓ Убрал в карантин: {ok_n}") } else { format!("✓ Убрал: {ok_n} · не вышло: {fail}") };
                }
            }
            SEC_RESTORE => {
                let n = self.sec_quarantine_n as u64;
                if n > 0 {
                    let title = format!("Вернуть из карантина {n} {}?", plural(n, "файл", "файла", "файлов"));
                    let lines = [
                        "Файлы вернутся туда, откуда были убраны; записи автозагрузки — на место.",
                        "Если там действительно был майнер или вирус — он снова сможет запускаться.",
                        "Делай это, только если уверен, что находка — ложная тревога.",
                    ];
                    let ok = ask::confirm(
                        self.hwnd,
                        self.scale,
                        &ask::Params { title: &title, why: "Карантин — страховка от ошибки", lines: &lines, ok_label: "Вернуть", cancel_label: "", danger: true },
                    );
                    if ok {
                        let (good, bad) = security::restore_all();
                        self.sec_quarantine_n = security::quarantine_count();
                        self.sec_msg = if bad == 0 { format!("✓ Вернул: {good}") } else { format!("Вернул: {good} · не вышло: {bad}") };
                    }
                }
            }
            SEC_PURGE => {
                let n = self.sec_quarantine_n as u64;
                if n > 0 {
                    let title = format!("Удалить {n} {} из карантина навсегда?", plural(n, "файл", "файла", "файлов"));
                    let lines = [
                        "Файлы удалятся безвозвратно (в корзину не попадут).",
                        "Если среди них окажется что-то нужное — восстановить будет неоткуда.",
                    ];
                    let ok = ask::confirm(
                        self.hwnd,
                        self.scale,
                        &ask::Params { title: &title, why: "Освобождает место, но обратной дороги нет", lines: &lines, ok_label: "Удалить навсегда", cancel_label: "", danger: true },
                    );
                    if ok {
                        let n2 = security::purge();
                        self.sec_quarantine_n = security::quarantine_count();
                        self.sec_msg = format!("✓ Карантин очищен: удалено {n2}");
                    }
                }
            }
            SEC_UP => self.sec_apps_scroll = self.sec_apps_scroll.saturating_sub(APP_ROWS),
            SEC_DOWN => {
                let max_start = self.sec_apps.len().saturating_sub(APP_ROWS);
                self.sec_apps_scroll = (self.sec_apps_scroll + APP_ROWS).min(max_start);
            }
            SEC_APP0..=SEC_APP_END => {
                self.sec_apps_sel = self.sec_apps_scroll + (id - SEC_APP0) as usize;
                self.sec_msg.clear();
            }
            SEC_REFRESH => {
                self.reload_apps();
                self.sec_msg = "✓ Список обновлён".into();
            }
            SEC_UNINSTALL => {
                let i = self.sec_apps_sel;
                if i < self.sec_apps.len() {
                    let a = self.sec_apps[i].clone();
                    let title = format!("Удалить «{}»?", a.name);
                    let mut lines: Vec<String> = vec![format!("Запустится родной деинсталлятор «{}» — как в «Параметры → Приложения».", a.name)];
                    lines.push("Появится окно мастера удаления — в нём можно передумать и нажать «Отмена».".into());
                    lines.push("Многие программы при удалении попросят права администратора — Windows спросит «Разрешить?». Это нормально.".into());
                    if !a.publisher.is_empty() {
                        lines.push(format!("Издатель: {}", a.publisher));
                    }
                    if a.size_kb > 0 {
                        lines.push(format!("Освободится примерно {}.", security::human_size(a.size_kb)));
                    }
                    let lr: Vec<&str> = lines.iter().map(|s| s.as_str()).collect();
                    let ok = ask::confirm(
                        self.hwnd,
                        self.scale,
                        &ask::Params { title: &title, why: "Программа ничего не удаляет молча", lines: &lr, ok_label: "Удалить", cancel_label: "", danger: true },
                    );
                    if ok {
                        self.sec_msg = match security::uninstall_app(&a) {
                            Ok(()) => format!("✓ Запустил удаление «{}». Когда мастер закончит — нажми «Обновить список».", a.name),
                            Err(e) => format!("Не удалось: {e}"),
                        };
                    }
                }
            }
            SIDETAB => {
                self.side_compact = !self.side_compact;
                self.settings.set_x("side_compact", if self.side_compact { "1" } else { "" });
                self.save();
                self.texture.clear();
                self.place_edit();
                if self.rec_view == 1 {
                    let (w, h) = self.ed_prev_px();
                    player::send(player::Cmd::Size(w, h));
                }
                trace(&format!("сайдбар: {}", if self.side_compact { "свёрнут" } else { "развёрнут" }));
                self.invalidate();
                return;
            }
            REC_GO => self.rec_toggle(false),
            REC_SHOT => self.rec_shot(false),
            REC_CUR => {
                let on = self.settings.x("rec_cur") == "0";
                self.settings.set_x("rec_cur", if on { "" } else { "0" });
            }
            REC_CROP => {
                let on = !self.settings.xon("rec_crop");
                self.settings.set_x("rec_crop", if on { "1" } else { "" });
            }
            REC_AUDIO => {
                let on = self.settings.x("rec_audio") == "0";
                self.settings.set_x("rec_audio", if on { "" } else { "0" });
            }
            REC_MIC => {
                let on = self.settings.x("rec_mic") == "0";
                self.settings.set_x("rec_mic", if on { "" } else { "0" });
                self.save();
            }
            REC_FPS0..=406 => {
                self.settings.set_x("rec_fps", if id == REC_FPS0 { "30" } else { "" });
            }
            REC_Q0..=409 => {
                let q = id - REC_Q0;
                self.settings.set_x("rec_q", if q == 1 { "" } else if q == 0 { "0" } else { "2" });
            }
            REC_FOLDER => {
                let d = rec::out_dir();
                let _ = std::fs::create_dir_all(&d);
                open_url(&d.to_string_lossy());
            }
            REC_DIR0..=456 => {
                if let Some(p) = self.rec_files.get(self.rec_scroll_vis() + (id - REC_DIR0) as usize).cloned() {
                    show_in_folder(&p);
                }
            }
            ED_DIR => {
                if let Some(p) = self.ed_path.clone() {
                    show_in_folder(&p);
                }
            }
            REC_FILE0..=416 => {
                if let Some(p) = self.rec_files.get(self.rec_scroll_vis() + (id - REC_FILE0) as usize).cloned() {
                    self.open_editor(p);
                }
            }
            REC_SEL0..=445 => {
                if let Some(p) = self.rec_files.get(self.rec_scroll_vis() + (id - REC_SEL0) as usize).cloned() {
                    if let Some(i) = self.rec_sel.iter().position(|q| *q == p) {
                        self.rec_sel.remove(i);
                    } else {
                        self.rec_sel.push(p);
                    }
                }
            }
            REC_JOIN => {
                if self.rec_sel.len() >= 2 && !self.rec_joining {
                    self.rec_joining = true;
                    self.rec_msg = format!(
                        "Склеиваю {} записи по порядку номеров… (видеокарта пересжимает, обычно быстрее, чем длятся ролики)",
                        self.rec_sel.len()
                    );
                    clipedit::send(clipedit::Cmd::Join(self.rec_sel.clone()));
                } else if self.rec_sel.len() < 2 {
                    self.rec_msg = "Отметь квадратиками слева хотя бы две записи — склею их по порядку номеров.".into();
                }
            }
            REC_HK0..=448 => {
                let t = (id - REC_HK0 + 1) as u8;
                if self.capturing && self.cap_target == t {
                    self.stop_capture();
                } else {
                    if self.capturing {
                        self.stop_capture();
                    }
                    self.start_capture();
                    self.cap_target = t;
                }
            }
            REC_OVL => {
                let on = self.settings.x("rec_ovl") == "0";
                self.settings.set_x("rec_ovl", if on { "" } else { "0" });
            }
            REC_HUD => {
                let on = self.settings.x("rec_hud") == "0";
                self.settings.set_x("rec_hud", if on { "" } else { "0" });
            }
            REC_XHIDE => {
                let on = self.settings.x("xh_hide_rec") == "0";
                self.settings.set_x("xh_hide_rec", if on { "" } else { "0" });
            }
            REC_CLEAN => {
                let on = self.settings.x("rec_clean") == "1";
                self.settings.set_x("rec_clean", if on { "0" } else { "1" });
                self.rec_msg = if on {
                    "«Чистый кадр» выключен: снимаю полностью.".into()
                } else {
                    "«Чистый кадр» включён: края с интерфейсом игры будут урезаны.".into()
                };
                self.save();
                self.invalidate();
            }
            REC_WM | REC_WM_Q => {
                let on = self.settings.x("wm") == "0";
                self.settings.set_x("wm", if on { "" } else { "0" });
                self.wm_sync();
            }
            ED_BACK => {
                player::send(player::Cmd::Close);
                self.rec_view = 0;
                self.ed_img = None;
                self.rec_refresh(false);
            }
            REC_AIMT => {
                let files = if !self.rec_sel.is_empty() {
                    self.rec_sel.clone()
                } else {
                    self.rec_files.iter().take(1).cloned().collect()
                };
                self.arm_montage(files);
                return;
            }
            ED_AIMT => {
                if let Some(p) = self.ed_path.clone() {
                    if player::playing() {
                        player::send(player::Cmd::Pause);
                    }
                    self.arm_montage(vec![p]);
                }
                return;
            }
            ED_PLAY => {
                if !player::broken() {
                    if player::playing() {
                        player::send(player::Cmd::Pause);
                    } else {
                        // в конце — с начала выделенного куска
                        if self.ed_pos >= self.ed_b - clipedit::TICKS / 10 || self.ed_pos >= self.ed_dur - clipedit::TICKS / 10 {
                            self.ed_pos = self.ed_a;
                            player::send(player::Cmd::Seek(self.ed_a));
                        }
                        player::send(player::Cmd::Play);
                    }
                } else if let Some(p) = &self.ed_path {
                    // встроенный плеер не справился — обычный плеер Windows
                    open_url(&p.to_string_lossy());
                }
            }
            ED_SAVE => {
                if !self.ed_busy && self.ed_dur > 0 {
                    let keep = vec![(self.ed_a, self.ed_b)];
                    if self.ed_a <= 0 && self.ed_b >= self.ed_dur {
                        self.ed_msg = "Сначала обрежь: потяни белые ручки по краям полосы.".into();
                        self.invalidate();
                        return;
                    }
                    if player::playing() {
                        player::send(player::Cmd::Pause);
                    }
                    self.ed_busy = true;
                    self.ed_msg = "Сохраняю… (видео пересжимается видеокартой, обычно быстрее, чем длится ролик)".into();
                    clipedit::send(clipedit::Cmd::Save(keep));
                }
            }
            ED_BAR => {}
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
        self.wm_sync();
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
        if looks_github_token(&q) {
            self.settings.ai_github = q.clone();
            self.save();
            SetWindowTextW(self.ai_edit, wide("").as_ptr());
            ai::push(ai::Role::Note, "✓ GitHub-токен сохранён (только на этом ПК). Теперь ИИ сможет читать репозитории, issues и PR.");
            self.invalidate();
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
        if !self.mt_files.is_empty() && preset.is_none() {
            // ждали идею для ИИ-монтажа — это она
            SetWindowTextW(self.ai_edit, wide("").as_ptr());
            ai::push(ai::Role::User, q.clone());
            let files = std::mem::take(&mut self.mt_files);
            montage::start(self.ai_cfg(), files, q);
            self.ai_scroll = 0;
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
        montage::hide_live();
        ai::ask(self.ai_cfg(), self.ai_context(), q);
        self.invalidate();
    }

    fn ai_cfg(&self) -> ai::Cfg {
        let pi = self.settings.ai_provider.min(ai::PROVIDERS.len() - 1);
        ai::Cfg {
            provider: pi,
            key: self.settings.ai_keys[pi].trim().to_string(),
            github_token: self.settings.ai_github.trim().to_string(),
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
        if (pi == 0 || !self.settings.ai_keys[pi].trim().is_empty()) && self.ai_models().is_empty() {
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
        let hidden: Vec<String> =
            (1..TAB_NAMES.len()).filter(|&t| t != TAB_WPN as usize && self.tab_hidden(t)).map(|t| format!("{} ({})", TAB_NAMES[t].0, TAB_KEYS[t - 1])).collect();
        let sec_ctx = if self.sec_scanning {
            "идёт проверка прямо сейчас".to_string()
        } else if self.sec_scanned {
            if self.sec_threats.is_empty() {
                "последняя проверка: чисто".to_string()
            } else {
                let high = self.sec_threats.iter().filter(|t| t.high).count();
                format!("последняя проверка: нашла {} (опасных {high})", self.sec_threats.len())
            }
        } else {
            "проверку ещё не запускали".to_string()
        };
        c += &format!("\nБезопасность: {sec_ctx}.");
        c += &format!(
            "\nРазделы меню: {}. Раздел «Оружие» скрыт совсем и не включается. «Повтор» (последние {} с, клавиша {}): {}.",
            if hidden.is_empty() { "показаны все".to_string() } else { format!("скрыты — {}", hidden.join(", ")) },
            self.replay_secs(),
            unsafe { keys::name(self.rec_vk(2)) },
            if !st.xon("rpl") {
                "выкл"
            } else if rec::replay_running() {
                "идёт"
            } else {
                "вкл, ждёт игру"
            }
        );
        c += &format!(
            "\nДиски: {}. Записи программы сохраняются в {}.",
            disk::summary(),
            rec::out_dir().display()
        );
        let tips = sysinfo::tips(sp, &l, self.game.is_roblox());
        if !tips.is_empty() {
            c += &format!("\nПодсказки программы: {}", tips.join(" | "));
        }
        // что видит пользователь справа (живое превью) и что оно напечатало в консоль — ИИ об этом не знает без нас
        let console: Vec<String> = webview2::console_lines();
        if self.ai_full {
            if webview2::active_visible() {
                c += "\nЖивое превью: справа открыта страница с последним веб-кодом (WebView2) — кнопки и анимации живые.";
            } else if webview2::last_error().is_some() {
                c += "\nЖивое превью недоступно (WebView2 не запустился) — пиши код аккуратно, он будет показан как текст.";
            } else {
                c += "\nЖивое превью: справа открыто превью последнего веб-кода (если оно веб). 3D — через Three.js с CDN, оно тоже откроется там.";
            }
            if !console.is_empty() {
                let tail = console.iter().rev().take(3).cloned().collect::<Vec<_>>();
                let tail = tail.into_iter().rev().collect::<Vec<_>>().join(" | ");
                c += &format!("\nОшибки консоли в превью (последние): {tail}");
            }
        }
        c
    }

    /// Пришёл ответ ИИ: выполнить его команды (если разрешено).
    unsafe fn on_ai(&mut self) {
        // свежий ответ ИИ — пересказываем помощником облачком над головой
        if let Some(t) = ai::last_ai_text() {
            if !t.is_empty() && t != self.ai_bubble_seen {
                self.ai_bubble_seen = t.clone();
                self.assistant.set_line(&t);
            }
        }
        // ИИ нарисовал картинку — ставим её прицелом
        let drawn = ai::DRAWN.lock().ok().and_then(|mut d| d.take());
        trace(&format!("on_ai drawn={:?} test={:?}", drawn, ai::TEST.lock().map(|t| t.clone()).unwrap_or_default()));
        let had_drawn = drawn.is_some();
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
        let mut changed = had_drawn;
        // голос распознан — как будто напечатали и нажали «Отправить»
        if let Some(r) = voice::take() {
            match r {
                Ok(t) => {
                    SetWindowTextW(self.ai_edit, wide(&t).as_ptr());
                    self.ai_send(None);
                }
                Err(e) => ai::push(ai::Role::Note, format!("⚠ Голос: {e}")),
            }
            changed = true;
        }
        if montage::take_done().is_some() {
            self.rec_refresh(false);
            changed = true;
        }
        let mut acts: Vec<String> = ai::ACTIONS.lock().map(|mut a| std::mem::take(&mut *a)).unwrap_or_default();
        changed |= !acts.is_empty();
        if let Some(i) = acts.iter().position(|a| a.starts_with("montage:")) {
            let idea = acts.remove(i)[8..].trim().to_string();
            // монтаж безопасен (только новый файл рядом с записями) — делаем сразу
            let files = if !self.mt_files.is_empty() {
                std::mem::take(&mut self.mt_files)
            } else if !self.rec_sel.is_empty() {
                self.rec_sel.clone()
            } else {
                rec::recent(1)
            };
            montage::start(self.ai_cfg(), files, idea);
        }
        if let Some(i) = acts.iter().position(|a| a.starts_with("draw:")) {
            let d = acts.remove(i);
            // рисование безопасно (только картинка для прицела) — делаем сразу
            ai::draw(d[5..].to_string());
        }
        // ИИ убирает / возвращает разделы меню (только вид программы — безопасно, сразу)
        while let Some(i) = acts.iter().position(|a| a.starts_with("hide:") || a.starts_with("show:")) {
            let a = acts.remove(i);
            let hide = a.starts_with("hide:");
            let ts = Self::tabs_from_words(&a[5..]);
            // «Оружие» скрыто насовсем — про него честно говорим, что не выйдет
            let (doable, blocked): (Vec<usize>, Vec<usize>) = ts.into_iter().partition(|&t| t != TAB_WPN as usize);
            for &t in &doable {
                self.set_tab_hidden(t, hide);
            }
            self.save();
            let mut note = String::new();
            if !doable.is_empty() {
                let names: Vec<&str> = doable.iter().map(|&t| TAB_NAMES[t].0).collect();
                note += &format!("✓ {} меню: {}. ", if hide { "Убрал из" } else { "Вернул в" }, names.join(", "));
            }
            if !blocked.is_empty() {
                note += "Раздел «Оружие» скрыт совсем — вернуть его нельзя.";
            } else if !note.is_empty() {
                note += "Вернуть — кнопка «Настройки» вверху.";
            }
            if !note.is_empty() {
                ai::push(ai::Role::Note, note);
            }
        }
        // ИИ просит открыть ссылку (видео, страницу) — только http(s)
        while let Some(i) = acts.iter().position(|a| a.starts_with("open:")) {
            let u = acts.remove(i)[5..].trim().to_string();
            if u.starts_with("https://") || u.starts_with("http://") {
                open_url(&u);
                ai::push(ai::Role::Note, format!("↗ Открыл в браузере: {}", u.chars().take(90).collect::<String>()));
            }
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
        // во время монтажа сообщения приходят часто — перерисовываем, только если это видно
        if changed || self.tab == TAB_AI || self.tab == TAB_REC {
            self.invalidate();
        }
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
            "wm_on" => {
                self.settings.set_x("wm", "");
                self.wm_sync();
            }
            "wm_off" => {
                self.settings.set_x("wm", "0");
                self.wm_sync();
            }
            "rec_on" => {
                if rec::recording() || rec::starting() || rec::finishing() {
                    ai::push(ai::Role::Note, "Запись уже идёт (или дописывается) — ничего не включаю.");
                } else {
                    self.rec_toggle(false);
                }
            }
            "rec_off" => {
                if rec::recording() {
                    self.rec_toggle(false);
                } else {
                    ai::push(ai::Role::Note, "Запись и так не идёт.");
                }
            }
            "shot" => self.rec_shot(false),
            "clip" => self.replay_save_now(),
            _ => {}
        }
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
        // оформление Roblox и доп. настройки графики
        rbxui::restore_font();
        rbxui::restore_tint();
        for k in ["ui_font", "ui_tint", "ui_transp", "ui_text", "motion", "rfull", "pstats", "nobadge", "noplist", "nochat"] {
            self.settings.set_x(k, "");
        }
        self.ui_msg.clear();
        self.tint_msg.clear();
        let gbs_ok = self.gbs_want().is_empty() || rbxset::sync_props(&self.gbs_want()).is_ok();
        if self.settings.xon("winopt") {
            boost::win_opt_restore(self.settings.x("winopt_prev"));
        }
        if self.settings.xon("fso") {
            boost::set_fso_off(false, &game::roblox_exes(None));
        }
        if self.settings.xon("mouse") {
            boost::mouse_restore(self.settings.x("mouse_prev"));
        }
        if self.settings.xon("anim") {
            boost::anim_restore(self.settings.x("anim_prev"));
        }
        if self.settings.xon("sticky") {
            boost::sticky_restore(self.settings.x("sticky_prev"));
        }
        keyclick::NO_WIN.store(false, Relaxed);
        for k in ["winopt", "winopt_prev", "fso", "mouse", "mouse_prev", "anim", "anim_prev", "sticky", "sticky_prev", "nowin"] {
            self.settings.set_x(k, "");
        }
        self.settings.rbx = game::Rbx::default();
        self.write_rbx(false);
        self.refresh_rbx_live();
        self.apply_color();
        self.boost_msg = if cap_ok && gbs_ok {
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
        // 2.9.3 клала файлы материалов, которые Roblox не читает, — один раз убрать их
        static CLEANED: std::sync::Once = std::sync::Once::new();
        CLEANED.call_once(|| {
            std::thread::spawn(rbxtex::cleanup_retired);
        });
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
        // настройки самого Roblox (меньше движения, меню) — пока он закрыт
        if !self.gbs_want().is_empty() {
            let _ = rbxset::sync_props(&self.gbs_want());
        }
        if self.settings.xon("fso") {
            boost::set_fso_off(true, &game::roblox_exes(None));
        }
        // шрифт и значки: Roblox обновился (новая папка) — поставить снова
        let font = self.settings.x("ui_font").to_string();
        let tint = self.settings.x("ui_tint").to_string();
        if !font.is_empty() || !tint.is_empty() {
            std::thread::spawn(move || reapply_ui(&font, &tint));
        }
        // свои текстуры: Roblox обновился — поставить снова (в фоне, чтобы окно не подвисало)
        if !self.settings.tex.is_empty() {
            let tex = self.settings.tex.clone();
            std::thread::spawn(move || reapply_tex(&tex));
        }
    }


    // ---------- оформление Roblox ----------
    /// Настройки самого Roblox, которые мы ведём: (тип, имя, значение; None — вернуть как было).
    fn gbs_want(&self) -> Vec<(&'static str, &'static str, Option<String>)> {
        let st = &self.settings;
        let tr = match st.x("ui_transp") {
            "1" => Some("1"),
            "2" => Some("0.5"),
            "3" => Some("0"),
            _ => None,
        };
        let ts = match st.x("ui_text") {
            "1" => Some("1"),
            "2" => Some("2"),
            "3" => Some("4"),
            _ => None,
        };
        let mut v: Vec<(&'static str, &'static str, Option<String>)> = vec![
            ("bool", "ReducedMotion", st.xon("motion").then(|| "true".to_string())),
            ("float", "PreferredTransparency", tr.map(String::from)),
            ("token", "PreferredTextSize", ts.map(String::from)),
            ("bool", "Fullscreen", st.xon("rfull").then(|| "true".to_string())),
            ("bool", "PerformanceStatsVisible", st.xon("pstats").then(|| "true".to_string())),
            ("bool", "BadgeVisible", st.xon("nobadge").then(|| "false".to_string())),
            ("bool", "PlayerListVisible", st.xon("noplist").then(|| "false".to_string())),
            ("bool", "ChatVisible", st.xon("nochat").then(|| "false".to_string())),
        ];
        v.retain(|(_, n, val)| val.is_some() || rbxset::prop_changed(n));
        v
    }

    /// Записать настройки Roblox сейчас (если Roblox закрыт). Возвращает сообщение.
    fn sync_gbs(&mut self) -> String {
        let want = self.gbs_want();
        if want.is_empty() {
            return "✓ Как в самом Roblox.".into();
        }
        match rbxset::sync_props(&want) {
            Ok(_) => "✓ Записал в настройки Roblox — увидишь при следующем запуске Roblox.".into(),
            Err(e) => {
                if self.schedule_restart() {
                    "Roblox открыт — запишу при перезапуске: через 5 с сам перезапущу Roblox (не надо — «✕ Не перезапускать»).".into()
                } else {
                    e
                }
            }
        }
    }

    /// Шрифты Roblox для предпросмотра на кнопках (Windows грузит их только для этой программы).
    unsafe fn load_ui_fonts(&mut self) {
        for f in self.ui_fonts.drain(..) {
            if !f.is_null() {
                DeleteObject(f);
            }
        }
        for (id, _, _, _, face) in rbxui::FONT_PRESETS.iter() {
            let mut h: HFONT = null_mut();
            if let Some(path) = rbxui::font_file(id) {
                let w = wide(&path.to_string_lossy());
                if AddFontResourceExW(w.as_ptr(), FR_PRIVATE, std::ptr::null()) > 0 {
                    let px = if *id == "pixel" { self.s(9) } else { self.s(15) };
                    h = font(px, FW_NORMAL as i32, false, face);
                }
            }
            self.ui_fonts.push(h);
        }
    }

    unsafe fn font_click(&mut self, i: usize) {
        if i == 0 {
            rbxui::restore_font();
            self.settings.set_x("ui_font", "");
            self.ui_msg = "✓ Шрифт Roblox — снова родной (перезапусти Roblox).".into();
            return;
        }
        let src = if i <= rbxui::FONT_PRESETS.len() {
            rbxui::FONT_PRESETS[i - 1].0.to_string()
        } else {
            match xhair::pick_file(self.hwnd, "Шрифты (TTF, OTF)\0*.ttf;*.otf\0Все файлы\0*.*\0\0", "Свой шрифт для Roblox") {
                Some(p) => p,
                None => return,
            }
        };
        self.ui_msg = match rbxui::apply_font(&src) {
            Ok(_) => {
                self.settings.set_x("ui_font", &src);
                let tail = self.restart_hint();
                format!("✓ Шрифт Roblox → «{}». {tail}", rbxui::font_name(&src))
            }
            Err(e) => format!("Не получилось: {e}"),
        };
    }

    unsafe fn tint_click(&mut self, i: usize) {
        if self.ui_busy {
            return;
        }
        if i == 0 {
            rbxui::restore_tint();
            self.settings.set_x("ui_tint", "");
            self.tint_msg = "✓ Значки Roblox — снова родные (перезапусти Roblox).".into();
            return;
        }
        let Some(t) = rbxui::TINTS.get(i - 1) else { return };
        let id = t.0.to_string();
        self.tint_msg = format!("Перекрашиваю значки Roblox: {}…", t.1);
        self.ui_busy = true;
        let hwnd = self.hwnd as isize;
        std::thread::spawn(move || {
            let res = rbxui::apply_tint(&id);
            if let Ok(mut d) = UI_DONE.lock() {
                *d = Some((id, res));
            }
            unsafe {
                PostMessageW(hwnd as HWND, WM_APP_UI, 0, 0);
            }
        });
    }

    fn on_ui_done(&mut self) {
        self.ui_busy = false;
        let Some((id, res)) = UI_DONE.lock().ok().and_then(|mut d| d.take()) else { return };
        self.tint_msg = match res {
            Ok(n) => {
                self.settings.set_x("ui_tint", &id);
                self.save();
                let tail = self.restart_hint();
                format!("✓ Значки Roblox → {} ({n} картинок). {tail}", rbxui::tint_name(&id))
            }
            Err(e) => format!("Не получилось: {e}"),
        };
    }

    /// Сообщение на «Графике» на ~10 секунд (поверх состояния Roblox).
    fn gfx_note(&mut self, m: String) {
        self.restart_msg = m;
        self.msg_until = self.ticks + 100;
    }

    /// Хвост сообщения: что сделать, чтобы увидеть изменения (и запланировать перезапуск Roblox).
    fn restart_hint(&mut self) -> &'static str {
        if self.schedule_restart() {
            "Roblox читает файлы только при запуске — через 5 с сам перезапущу его и верну в ту же игру (не надо — «✕ Не перезапускать»)."
        } else if boost::roblox_running() {
            "Roblox открыт — он увидит это только после перезапуска: кнопка «↻ Перезапустить Roblox»."
        } else {
            "Заходи в Roblox — уже стоит."
        }
    }

    // ---------- свои текстуры и звуки ----------
    /// Поискать в установленном Roblox, что можно поменять, и как выглядят родные текстуры (в фоне).
    fn tex_rescan(&mut self) {
        let hwnd = self.hwnd as isize;
        std::thread::spawn(move || {
            rbxtex::cleanup_retired();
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
            Some(src) => {
                let base = rbxtex::base_of(src);
                rbxtex::presets_for(id).iter().position(|(p, _)| *p == base).map(|i| i + 1).unwrap_or(7)
            }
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
            let tail = self.restart_hint();
            self.tex_msg = format!("✓ {name} — снова родная. {tail}");
            return;
        }
        let src = if i <= 6 {
            let p = rbxtex::presets_for(id)[i - 1].0;
            if self.tex_colored() {
                rbxtex::with_color(p, &self.body_color())
            } else {
                p.to_string()
            }
        } else {
            match xhair::pick_file(self.hwnd, "Картинки (PNG, JPG)\0*.png;*.jpg;*.jpeg\0Все файлы\0*.*\0\0", "Картинка для текстуры Roblox") {
                Some(path) => path,
                None => return,
            }
        };
        self.tex_msg = format!("Рисую «{}» для: {name}…", rbxtex::source_name(&src));
        self.start_tex_job(id, src);
    }

    /// Варианты в ряду звука: у смерти есть ещё классический «Oof!».
    fn snd_opts(id: &str) -> &'static [&'static str] {
        if id == "s_death" {
            &["Родной", "Тишина", "Oof!", "Свой…"]
        } else {
            &["Родной", "Тишина", "Свой файл…"]
        }
    }

    /// У цели можно выбрать цвет (солнце, луна).
    fn tex_colored(&self) -> bool {
        matches!(self.tex_target, "sun" | "moon")
    }

    /// Выбранный цвет солнца / луны («» — как в узоре).
    fn body_color(&self) -> String {
        self.settings.x(&format!("{}_col", self.tex_target)).to_string()
    }

    /// Цвет солнца / луны: запомнить и сразу перекрасить, если стоит готовая форма.
    fn texcol_click(&mut self, i: usize) {
        if self.tex_busy || !self.tex_colored() {
            return;
        }
        let hex = if i == 0 { "" } else { rbxtex::BODY_COLORS.get(i - 1).map(|c| c.0).unwrap_or("") };
        let key = format!("{}_col", self.tex_target);
        self.settings.set_x(&key, hex);
        self.save();
        self.tiles.borrow_mut().retain(|(k, _, _)| !k.starts_with("p:"));
        let id = self.tex_target;
        let name = Self::tex_name(id);
        let cname = if i == 0 { "свой цвет узора".to_string() } else { rbxtex::BODY_COLORS[i - 1].1.to_lowercase() };
        match self.tex_src(id).map(|s| rbxtex::base_of(s).to_string()) {
            Some(base) if rbxtex::presets_for(id).iter().any(|(p, _)| *p == base) && !base.ends_with("_none") => {
                let src = rbxtex::with_color(&base, hex);
                self.tex_msg = format!("Перекрашиваю: {name} — {cname}…");
                self.start_tex_job(id, src);
            }
            _ => {
                self.tex_msg = format!("Цвет — {cname}. Теперь нажми на форму выше: она встанет в этом цвете.");
            }
        }
    }

    unsafe fn snd_click(&mut self, row: usize, opt: usize) {
        if self.tex_busy {
            return;
        }
        let Some(id) = self.tex_scan.as_ref().and_then(|(_, s, _)| s.get(row).copied()) else { return };
        let name = Self::tex_name(id);
        let n = Self::snd_opts(id).len();
        if opt >= n {
            return;
        }
        // 0 родной, 1 тишина, 2 «Oof!» (только у смерти), последний — свой файл
        let opt = if opt == n - 1 { 9 } else { opt };
        match opt {
            2 => {
                self.snd_msg = format!("Ставлю: {name} — классический «Oof!»…");
                self.start_tex_job(id, rbxtex::OOF.to_string());
            }
            0 => {
                rbxtex::restore(id);
                self.settings.tex.retain(|(m, _)| m != id);
                self.save();
                let tail = self.restart_hint();
                self.snd_msg = format!("✓ {name} — снова родной звук. {tail}");
            }
            1 => {
                self.snd_msg = format!("Ставлю: {name} — тишина…");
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
                self.settings.tex.push((id.clone(), src.clone()));
                self.save();
                self.tiles.borrow_mut().retain(|(k, _, _)| !k.starts_with("f:"));
                let failed = rbxtex::failed_roots(&id);
                let tail = if failed.iter().any(|r| game::is_xbox(r)) {
                    "Но твой Roblox из Microsoft Store/Xbox (C:\\XboxGames) Windows не дала изменить — запускай Roblox кнопкой «Проверить в Crossroads» (она открывает обычный Roblox, где всё стоит)."
                } else {
                    self.restart_hint()
                };
                let what = if src == rbxtex::MUTE { "без звука".to_string() } else { format!("«{}»", rbxtex::source_name(&src)) };
                format!("✓ {name} → {what}. {tail}")
            }
            Err(e) => format!("Не получилось: {e}"),
        };
        self.tex_stale = rbxtex::stale_in_running();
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
                Some(src) if !rbxtex::presets_for(self.tex_target).iter().any(|(p, _)| *p == rbxtex::base_of(src)) => Some(format!("f:{src}")),
                _ => None,
            },
            _ => {
                let p = rbxtex::presets_for(self.tex_target)[i - 1].0;
                Some(format!("p:{}", rbxtex::with_color(p, &self.body_color())))
            }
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
        let cpu_hot = self.settings.smart_live && self.game.pid != 0 && l.valid && (l.cpu >= 80.0 || l.ram >= 88.0);
        let fps_drop = self.fps_watch_tick();
        let fps_hot = self.fps_hot_until.is_some_and(|t| t > std::time::Instant::now());
        let hot = cpu_hot || fps_hot;
        if let Some((fps, base)) = fps_drop {
            self.smart_boost = true;
            self.smart_msg = format!(
                "⚡ FPS просел: {fps:.0} вместо обычных {base:.0} — включил ускорение: игре приоритет у процессора и видеокарты, фон притормозил, лишняя память освобождена."
            );
            self.run_boost();
            ai::push(ai::Role::Note, self.smart_msg.clone());
        } else if hot != self.smart_boost {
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

    /// Раз в 2 с (вместе с нагрузкой): FPS игры. Вернёт (сейчас, обычно), если только что поймали просадку.
    fn fps_watch_tick(&mut self) -> Option<(f32, f32)> {
        let on = self.settings.smart_live && self.game.pid != 0 && self.fps_test.is_none();
        if !on {
            if self.fps_watch.take().is_some() {
                self.fps_hot_until = None;
            }
            if self.game.pid == 0 {
                self.fps_drops = 0;
            }
            return None;
        }
        let fg = self.game_foreground();
        if self.fps_watch.is_none() {
            if !fg || self.ticks < self.fps_watch_retry {
                return None;
            }
            let h = boost::main_window(self.game.pid);
            if h.is_null() {
                return None;
            }
            match fpsmeter::start_watch(h as isize) {
                Ok(meter) => {
                    self.fps_watch = Some(FpsWatch {
                        meter,
                        hwnd: h as isize,
                        last_frames: fpsmeter::frames_watch(),
                        last: std::time::Instant::now(),
                        base: 0.0,
                        samples: 0,
                        low: 0,
                        fps: 0.0,
                    });
                }
                Err(_) => self.fps_watch_retry = self.ticks.wrapping_add(600), // через минуту
            }
            return None;
        }
        let w = self.fps_watch.as_mut()?;
        let alive = unsafe { IsWindow(w.hwnd as HWND) != 0 };
        if !alive {
            self.fps_watch = None;
            return None;
        }
        let now = std::time::Instant::now();
        let dt = now.duration_since(w.last).as_secs_f32().max(0.05);
        let f = fpsmeter::frames_watch();
        let fps = f.saturating_sub(w.last_frames) as f32 / dt;
        w.last = now;
        w.last_frames = f;
        if !fg || dt > 4.0 {
            // игра свёрнута / в другом окне — кадров и не должно быть
            w.low = 0;
            return None;
        }
        w.fps = fps;
        w.samples += 1;
        if w.samples <= 2 {
            return None; // первые секунды — разгон захвата
        }
        if w.base <= 0.0 {
            w.base = fps;
            return None;
        }
        if fps >= w.base * 0.8 {
            // обычный кадр: среднее подстраивается (быстрее вверх, медленнее вниз)
            let k = if fps > w.base { 0.3 } else { 0.08 };
            w.base += (fps - w.base) * k;
            w.low = 0;
            return None;
        }
        if w.base < 25.0 || fps < 3.0 {
            return None; // меню / загрузка / пауза — не просадка
        }
        if fps < w.base * 0.7 {
            w.low += 1;
        }
        let cooled = self.fps_hot_until.map_or(true, |t| now > t);
        if w.low >= 2 && cooled {
            w.low = 0;
            let (hwnd, base) = (w.hwnd, w.base);
            self.fps_hot_until = Some(now + std::time::Duration::from_secs(90));
            self.fps_drops += 1;
            // освободить память, которую фоновые программы держат без дела (приоритеты — в run_boost)
            let _ = boost::trim_background(self.game.pid);
            overlay::note(hwnd, &format!("FPS просел до {fps:.0} — включил ускорение"), 3.5);
            return Some((fps, base));
        }
        None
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
        let want = !self.tab_hidden(TAB_XHAIR as usize) && !(CAPTURE_HIDE.load(Relaxed) && self.hide_aim()) && if ours { self.tab == TAB_XHAIR } else { self.game_foreground() || target };
        let look = self.settings.xh.clone();
        let sc = self.scale;
        self.xhair.update(&look, sc, self.xh_img.as_ref(), want);
    }

    /// Живой помощник в углу экрана: виден, когда запущен Roblox (на время записи/скриншота — если не выключил).
    unsafe fn update_assistant(&mut self) {
        let master = self.settings.x("asst_off") != "1";
        let hide_pet = match CAPTURE_HIDE_KIND.load(Relaxed) {
            1 => self.settings.x("asst_rec") == "1",  // при записи — только если включил
            2 => self.settings.x("asst_shot") == "1", // при скриншоте — тоже только по желанию
            _ => false,
        };
        let want = master && self.game.is_roblox() && !(CAPTURE_HIDE.load(Relaxed) && hide_pet);
        let hot = self.fps_hot_until.is_some_and(|t| t > std::time::Instant::now());
        let size = self.settings.x("asst_size").parse::<u8>().unwrap_or(1).min(2);
        let corner = self.settings.x("asst_corner").parse::<u8>().unwrap_or(0).min(3);
        let use_skin = self.settings.x("asst_skin") != "0"; // по умолчанию — свой скин
        let skin = if use_skin { self.rbx.avatar_full.as_ref() } else { None };
        let alpha_i = self.settings.x("asst_alpha").parse::<u8>().unwrap_or(0).min(3);
        let alpha8 = [255u8, 220, 180, 130][alpha_i as usize];
        let bubble = self.settings.x("asst_bubble") != "0"; // по умолчанию — облачко
        let fx = self.settings.x("asst_fx") != "0"; // по умолчанию — искры и ноты
        let kill = self.settings.x("asst_kill") == "1"; // по умолчанию выключено
        killwatch::set_enabled(kill);
        if kill {
            killwatch::set_target(self.game_hwnd as isize);
            killwatch::set_cfg(self.ai_cfg());
        }
        for phrase in killwatch::take_events() {
            self.assistant.set_line(&phrase);
            self.assistant.poke_happy();
            let n = self.settings.x("asst_kills").parse::<u64>().unwrap_or(0) + 1;
            self.settings.set_x("asst_kills", &n.to_string());
            self.save();
        }
        self.assistant
            .set_state(want, hot, ai::BUSY.load(Relaxed), size, corner, self.scale, skin, alpha8, bubble, fx);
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
        // замер FPS: первая половина — без ускорения (для сравнения)
        if self.fps_test.as_ref().is_some_and(|t| t.phase < 2) {
            self.boost.restore_all();
            self.boosted.clear();
            return;
        }
        let s = &self.settings;
        let sb = self.smart_boost;
        // при перегрузе — приоритет и фон, а питание только если включено (тихий режим не ломаем)
        let want = boost::Want { prio: s.boost_prio || sb, background: s.boost_bg || sb, power: s.boost_power, trim_now: s.boost_trim };
        let pid = if self.game.pid != 0 { Some(self.game.pid) } else { None };
        let fg = self.game_foreground();
        let names = self.boost.tick(&want, pid, fg);
        if names != self.boosted {
            self.boosted = names;
            self.invalidate();
        }
    }

    /// «Замерить FPS»: считаем кадры окна игры 8 с без ускорения, потом 8 с с ускорением.
    unsafe fn fps_test_toggle(&mut self) {
        if let Some(t) = self.fps_test.take() {
            overlay::note(t.hwnd, "", 0.0);
            t.meter.stop();
            self.boost_msg = "Замер остановлен.".into();
            self.run_boost();
            return;
        }
        if self.game.pid == 0 {
            self.boost_msg = "Сначала запусти игру — замер считает кадры её окна.".into();
            return;
        }
        let h = boost::main_window(self.game.pid);
        if h.is_null() {
            self.boost_msg = "Не нашёл окно игры — разверни её и нажми ещё раз.".into();
            return;
        }
        match fpsmeter::start(h as isize) {
            Ok(meter) => {
                self.boost.restore_all();
                self.boosted.clear();
                let now = std::time::Instant::now();
                self.fps_test = Some(FpsTest {
                    meter,
                    hwnd: h as isize,
                    phase: 0,
                    acc: 0.0,
                    frames: 0,
                    last_frames: fpsmeter::frames(),
                    last: now,
                    started: now,
                    without: 0.0,
                });
                self.boost_msg = "Замер FPS: переключаюсь в игру. 8 с без ускорения, потом 8 с с ускорением —                                   стой на месте или делай одно и то же."
                    .into();
                overlay::note(h as isize, "Замер FPS · готовлюсь…", 4.0);
                if boost::is_iconic(h) {
                    ShowWindow(h, SW_RESTORE);
                }
                SetForegroundWindow(h);
            }
            Err(e) => self.boost_msg = e,
        }
    }

    /// Раз в 100 мс, пока идёт замер. Считаем только время, когда игра на переднем плане.
    fn fps_test_tick(&mut self) {
        const WARM: f32 = 1.5;
        const MEAS: f32 = 8.0;
        let Some(t) = self.fps_test.as_mut() else { return };
        let now = std::time::Instant::now();
        let dt = now.duration_since(t.last).as_secs_f32();
        t.last = now;
        let f = fpsmeter::frames();
        let df = f.saturating_sub(t.last_frames);
        t.last_frames = f;
        let (alive, fg) = unsafe { (IsWindow(t.hwnd as HWND) != 0, GetForegroundWindow() as isize == t.hwnd) };
        if !alive || t.started.elapsed().as_secs() > 150 {
            let t = self.fps_test.take();
            if let Some(t) = t {
                overlay::note(t.hwnd, "", 0.0);
                t.meter.stop();
            }
            self.boost_msg = if alive {
                "Замер не закончился: ты почти не был в игре. Нажми «Замерить FPS» и останься в игре на 20 с.".into()
            } else {
                "Замер прерван: игра закрылась.".into()
            };
            self.run_boost();
            self.invalidate();
            return;
        }
        if !fg {
            return;
        }
        t.acc += dt;
        t.frames += df;
        let hwnd = t.hwnd;
        let mut boost_now = false;
        let mut done: Option<(f32, f32)> = None;
        match t.phase {
            0 | 2 if t.acc >= WARM => {
                t.phase += 1;
                t.acc = 0.0;
                t.frames = 0;
            }
            1 if t.acc >= MEAS => {
                t.without = t.frames as f32 / t.acc;
                t.phase = 2;
                t.acc = 0.0;
                t.frames = 0;
                boost_now = true;
            }
            3 if t.acc >= MEAS => done = Some((t.without, t.frames as f32 / t.acc)),
            _ => {}
        }
        let (phase, acc) = (t.phase, t.acc);
        if let Some((a, b)) = done {
            if let Some(t) = self.fps_test.take() {
                t.meter.stop();
            }
            let pct = (b - a) / a.max(1.0) * 100.0;
            let hz = self.spec.hz as f32;
            let mut msg = format!("Замер FPS: без ускорения {a:.0} → с ускорением {b:.0} ({pct:+.0}%).");
            if hz > 20.0 && a >= hz * 0.93 && b >= hz * 0.93 {
                msg += &format!(
                    " Оба раза — предел экрана {hz:.0} Гц: игра выдаёт столько, сколько экран показывает. \
                     Ускорение даёт запас на тяжёлые моменты."
                );
            } else if pct < 3.0 {
                msg += " Ускорение Windows почти ничего не добавило — FPS упирается в видеокарту и графику. \
                        Сильнее всего поможет «⚡ Максимум FPS» во вкладке «Графика» + перезапуск Roblox.";
            } else {
                msg += " Ускорение работает.";
            }
            self.boost_msg = msg;
            overlay::note(hwnd, &format!("FPS: {a:.0} без ускорения → {b:.0} с ускорением ({pct:+.0}%)"), 7.0);
            self.run_boost();
            self.invalidate();
            return;
        }
        let text = match phase {
            0 => "Замер FPS · готовлюсь…".to_string(),
            1 => format!("Замер FPS · без ускорения · {:.0} с", (MEAS - acc).max(0.0).ceil()),
            2 => "Замер FPS · включаю ускорение…".to_string(),
            _ => format!("Замер FPS · с ускорением · {:.0} с", (MEAS - acc).max(0.0).ceil()),
        };
        overlay::note(hwnd, &text, 2.0);
        if boost_now {
            self.run_boost();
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
        let gbs = self.gbs_want();
        let font = self.settings.x("ui_font").to_string();
        let tint = self.settings.x("ui_tint").to_string();
        std::thread::spawn(move || {
            let msg = boost::restart_roblox(game::installed_exe(), |exe| {
                let _ = rbxset::sync_props(&gbs);
                reapply_ui(&font, &tint);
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

    fn restart_label(&self) -> String {
        if self.restarting {
            "Перезапускаю…".into()
        } else if self.auto_rs != 0 {
            format!("✕ Не перезапускать ({} с)", (self.auto_rs.saturating_sub(self.ticks) + 9) / 10)
        } else if self.restart_armed > self.ticks {
            "Точно? Нажми ещё раз".into()
        } else if self.game.is_roblox() {
            "↻ Перезапустить Roblox".into()
        } else {
            "▶ Запустить Roblox".into()
        }
    }

    /// Roblox читает свои файлы только при запуске: после смены текстуры, звука, шрифта или значков
    /// перезапускаем его сами через 5 секунд (каждое новое изменение — отсрочка, кнопка — отмена).
    fn schedule_restart(&mut self) -> bool {
        if self.restarting || self.settings.x("autors") == "0" || !boost::roblox_running() {
            return false;
        }
        self.auto_rs = self.ticks.wrapping_add(50).max(1);
        true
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
            // честно: прочитать файлы обратно и посчитать, сколько наших настроек реально на месте
            let (found, total) = game::verify(&self.settings.rbx, exe.as_deref());
            let ver = if total > 0 && found < total {
                format!(" Проверка чтением: {found}/{total} — часть файлов закреплена или старая версия (обнови Roblox).")
            } else if total > 0 {
                format!(" Проверка чтением: {found}/{total} на месте.")
            } else {
                String::new()
            };
            self.rbx_status = if def {
                format!("Всё как в самом Roblox ({ok} папк.). Перезапусти Roblox.")
            } else if self.game.is_roblox() {
                format!("Сохранено. Перезапусти Roblox, чтобы применилось.{ver}")
            } else {
                format!("Сохранено — применится при следующем запуске Roblox.{ver}")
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
            if became_roblox && self.settings.ai_auto {
                // «ИИ сам включает безопасное» — честно докладываем, что сделано
                ai::push(
                    ai::Role::Note,
                    "Вижу Roblox — включил безопасное сам: твои настройки графики записаны в файлы настроек Roblox + высокий приоритет игре и видеокарте. Никаких читов: только файлы настроек и приоритеты Windows. Отключить — галочка «ИИ сам включает функции программы» внизу чата, вернуть всё как было — кнопка «↺ Вернуть всё как было».",
                );
                if !self.settings.fps_cap {
                    ai::push(
                        ai::Role::Note,
                        "«FPS не вырос» чаще всего упирается в лимит 60 кадров: вкладка «FPS» → «Снять лимит 60 FPS» (применится после перезапуска Roblox).",
                    );
                }
            }
            if roblox_closed {
                self.reapply_roblox_files();
            }
            self.refresh_rbx_live();
            self.invalidate();
        }
        self.game_hwnd = if self.game.pid != 0 { boost::main_window(self.game.pid) } else { null_mut() };
        keyclick::GAME_PID.store(self.game.pid, Relaxed);
        weapons::GAME_PID.store(self.game.pid, Relaxed);
        keyclick::NO_WIN.store(self.settings.xon("nowin"), Relaxed);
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
        self.cap_target = 0;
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
                if self.cap_target == 20 {
                    // общий запуск: клавиша или боковая кнопка мыши (ЛКМ нельзя, ПКМ — отдельной кнопкой)
                    if !keys::allowed(vk) {
                        continue;
                    }
                    if self.kb.iter().any(|b| b.vk == vk) {
                        self.kb_msg = format!("{} уже в списке клавиш — для запуска выбери другую", keys::name(vk));
                    } else if vk == SHARED.hotkey.load(Relaxed) || vk == self.rec_vk(0) || vk == self.rec_vk(1) {
                        self.kb_msg = format!("{} — уже клавиша кликера или записи, выбери другую", keys::name(vk));
                    } else {
                        keyclick::TRIGGER.store(vk, Relaxed);
                        self.settings.set_x("kb_trig", &vk.to_string());
                        self.kb_msg = format!("✓ Держишь {} — работают все клавиши из списка", keys::name(vk));
                        self.save();
                    }
                    self.stop_capture();
                    return;
                }
                if self.cap_target >= 10 {
                    // клики на клавишах: клавиатура и боковые кнопки мыши (ЛКМ / ПКМ нельзя)
                    let i = (self.cap_target - 10) as usize;
                    if !keys::allowed(vk) {
                        continue;
                    }
                    if i < self.kb.len() {
                        if self.kb.iter().enumerate().any(|(j, b)| j != i && b.vk == vk) {
                            self.kb_msg = format!("{} уже назначена — выбери другую клавишу", keys::name(vk));
                        } else if vk == keyclick::TRIGGER.load(Relaxed) {
                            self.kb_msg = format!("{} — это кнопка запуска всех клавиш, выбери другую", keys::name(vk));
                        } else if vk == SHARED.hotkey.load(Relaxed) || vk == self.rec_vk(0) || vk == self.rec_vk(1) {
                            self.kb_msg = format!("{} — уже клавиша кликера или записи, выбери другую", keys::name(vk));
                        } else {
                            self.kb[i].vk = vk;
                            if keyclick::is_mouse(vk) && self.kb[i].button == keyclick::KEY {
                                self.kb[i].button = 0;
                            }
                            if !keyclick::ON.load(Relaxed) {
                                keyclick::ON.store(true, Relaxed);
                                self.settings.set_x("kb_on", "1");
                            }
                            let b = self.kb[i];
                            self.kb_msg = if b.button == keyclick::KEY {
                                format!("✓ Держишь {} — программа сама жмёт её каждые {} мс", keys::name(vk), b.ms)
                            } else {
                                format!("✓ Держишь {} — кликает {} каждые {} мс", keys::name(vk), keyclick::button_name(b.button), b.ms)
                            };
                            self.kb_apply(false);
                        }
                    }
                    self.stop_capture();
                    return;
                }
                if self.cap_target != 0 {
                    // клавиши записи: только клавиатура (кнопки мыши Windows так не ловит)
                    if vk > 6 && keys::allowed(vk) {
                        let idx = (self.cap_target as usize).clamp(1, 3) - 1;
                        let taken = (0..3).any(|j| j != idx && self.rec_vk(j) == vk);
                        if vk == SHARED.hotkey.load(Relaxed) || taken {
                            self.rec_msg = format!("{} уже занята (кликер или другая кнопка записи) — выбери другую", keys::name(vk));
                        } else {
                            self.settings.set_x(["hk_rec", "hk_shot", "hk_rpl"][idx], &vk.to_string());
                            self.reg_hotkeys();
                            let fail = if idx == 2 { self.rpl_hk_fail } else { self.rec_hk_fail };
                            self.rec_msg = if fail {
                                format!("Не вышло: {} занята другой программой — выбери другую", keys::name(vk))
                            } else {
                                format!("✓ Теперь {} — клавиша {}", ["запись", "скриншот", "«сохранить повтор»"][idx], keys::name(vk))
                            };
                            self.save();
                        }
                        self.stop_capture();
                        return;
                    }
                    continue;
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
        if self.rec_view == 1 {
            let (w, h) = self.ed_prev_px();
            player::send(player::Cmd::Size(w, h));
        }
        self.invalidate();
    }

    /// Текст поверх фото-фона: тёмная тень 1px + светлые буквы — читается на любом участке картинки.
    unsafe fn text_photo(&self, hdc: HDC, s: &str, r: &RECT, font: HFONT, color: u32, flags: u32) {
        let o = self.s(1).max(1);
        let halo = if dark() { rgb(44, 33, 26) } else { rgb(251, 246, 237) };
        // подложка в 4 стороны + по диагонали — буквы отделяются от фото
        for (dx, dy) in [(-o, 0), (o, 0), (0, -o), (0, o), (-o, -o), (o, -o), (-o, o), (o, o)] {
            let sh = rect(r.left + dx, r.top + dy, r.right + dx, r.bottom + dy);
            text(hdc, s, &sh, font, halo, flags);
        }
        text(hdc, s, r, font, color, flags);
    }

    // ---------- рисование ----------
    unsafe fn paint(&mut self, hdc: HDC) {
        trace(&format!("paint tab={} view={}", self.tab, self.ai_view));
        let mut cr: RECT = std::mem::zeroed();
        GetClientRect(self.hwnd, &mut cr);
        let (cw, ch) = (cr.right.max(1), cr.bottom.max(1));

        // в разделе «ИИ» — глубокий космос вместо холодной бумаги (дыра + летящие звёзды)
        let bg_space = self.tab == TAB_AI;
        if self.texture.is_empty() || self.tex_size != (cw, ch) || self.bg_space != bg_space {
            self.texture = if bg_space { space::Space::base(cw, ch) } else { background_texture(cw, ch, self.s(HEADER), self.scale) };
            self.tex_size = (cw, ch);
            self.bg_space = bg_space;
        }

        // буфер — DIB, чтобы поверх GDI рисовать свечения и картинки прямо в пикселях; один на всё время
        let mem = CreateCompatibleDC(hdc);
        if self.back_bmp.is_null() || self.back_bits.is_null() || self.back_size != (cw, ch) {
            if !self.back_bmp.is_null() {
                DeleteObject(self.back_bmp);
                self.back_bmp = null_mut();
                self.back_bits = null_mut();
            }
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
                if !bmp.is_null() {
                    DeleteObject(bmp);
                }
                DeleteDC(mem);
                return;
            }
            self.back_bmp = bmp;
            self.back_bits = bits;
            self.back_size = (cw, ch);
        }
        let bits = self.back_bits;
        let old = SelectObject(mem, self.back_bmp);
        let n = (cw * ch) as usize;
        let buf = std::slice::from_raw_parts_mut(bits as *mut u32, n);
        buf.copy_from_slice(&self.texture[..n]);
        if bg_space {
            self.space_fx.draw_flying(buf, cw, ch);
        }

        self.glows.borrow_mut().clear();
        self.icon_reqs.borrow_mut().clear();
        self.chat_imgs.borrow_mut().clear();
        let boot_ms = self.boot.elapsed().as_secs_f32() * 1000.0;
        if boot_ms < SPLASH_MS {
            // экран загрузки; запоминаем его, чтобы потом плавно перейти к содержимому
            self.draw_splash(mem, cw, ch, boot_ms);
            GdiFlush();
            self.splash.clear();
            self.splash.extend_from_slice(buf);
        } else {
            if self.last_tab != self.tab {
                self.last_tab = self.tab;
                if boot_ms > SPLASH_MS {
                    self.page_fade = Some(std::time::Instant::now());
                    SetTimer(self.hwnd, TIMER_PGF, 15, None);
                }
            }
            if bg_space {
                glass_on(bits as *mut u32, cw, ch);
                DARK.store(true, Relaxed); // раздел «ИИ» — тёмный космос: светлые буквы, остальные разделы не трогаем
            }
            self.draw(mem, cw);
            if bg_space {
                DARK.store(self.settings.dark, Relaxed); // вернуть пользовательскую тему остальным вкладкам
            }
            glass_off();
            GdiFlush();
            {
                let mut px = Px { p: buf, w: cw, h: ch };
                for (r, rad, c, k) in self.glows.borrow().iter() {
                    px.glow(r, *rad, *c, *k, Some(&self.texture));
                }
                for (x, y, name, sel, size) in self.icon_reqs.borrow_mut().drain(..) {
                    if let Some(im) = icons::get(name, sel, size) {
                        px.image(&im, x - im.w / 2, y - im.h / 2, false);
                    }
                }
                for (url, x, y, w, h) in self.chat_imgs.borrow_mut().drain(..) {
                    if let Some(im) = preview::get(&url) {
                        // вписать с сохранением пропорций
                        let (iw, ih) = (im.w as f32, im.h as f32);
                        let k = ((w as f32 / iw).min(h as f32 / ih)).min(1.0);
                        let (dw, dh) = ((iw * k).round() as i32, (ih * k).round() as i32);
                        let im = if dw != im.w || dh != im.h { im.fit(dw, dh) } else { im };
                        px.image(&im, x + (w - im.w) / 2, y + (h - im.h) / 2, false);
                    }
                }
                self.draw_images(&mut px);
                if bg_space {
                    // еле заметный «пробив» света дыры сквозь тёмные панели — дыра далеко, но тень чувствуется
                    let r = (cw.min(ch) as f32 * 0.155) as i32;
                    px.deep_leak(cw / 2, (ch as f32 * 0.40) as i32, r);
                }
            }
            // перетекание с пустого холодного фона к странице
            if let Some(t0) = self.page_fade {
                let t = (t0.elapsed().as_secs_f32() / 0.13).clamp(0.0, 1.0);
                if t >= 1.0 {
                    self.page_fade = None;
                    KillTimer(self.hwnd, TIMER_PGF);
                } else {
                    let e = t * t * (3.0 - 2.0 * t);
                    let ai = (e * 256.0) as u32;
                    for (d, s2) in buf.iter_mut().zip(self.texture.iter()) {
                        let (dv, sv) = (*d, *s2);
                        // ai — сколько «новой» страницы показать (текстура = пусто)
                        let rb = (((dv & 0xFF00FF) * ai + (sv & 0xFF00FF) * (256 - ai)) >> 8) & 0xFF00FF;
                        let g = (((dv & 0xFF00) * ai + (sv & 0xFF00) * (256 - ai)) >> 8) & 0xFF00;
                        *d = rb | g;
                    }
                }
            }
            if boot_ms < SPLASH_MS + FADE_MS && self.splash.len() == n {
                let t = ((boot_ms - SPLASH_MS) / FADE_MS).clamp(0.0, 1.0);
                let ai = ((1.0 - t * t * (3.0 - 2.0 * t)) * 256.0) as u32;
                for (d, s) in buf.iter_mut().zip(self.splash.iter()) {
                    let (dv, sv) = (*d, *s);
                    let rb = (((sv & 0xFF00FF) * ai + (dv & 0xFF00FF) * (256 - ai)) >> 8) & 0xFF00FF;
                    let g = (((sv & 0xFF00) * ai + (dv & 0xFF00) * (256 - ai)) >> 8) & 0xFF00;
                    *d = rb | g;
                }
            }
        }

        BitBlt(hdc, 0, 0, cw, ch, mem, 0, 0, SRCCOPY);
        SelectObject(mem, old);
        DeleteDC(mem);
    }

    unsafe fn label(&self, hdc: HDC, txt: &str, y: i32) {
        let r = self.row(y, 16);
        let o = self.s(1).max(1);
        let halo = if dark() { rgb(44, 33, 26) } else { rgb(251, 246, 237) };
        for (dx, dy) in [(-o, 0), (o, 0), (0, -o), (0, o)] {
            let sh = rect(r.left + dx, r.top + dy, r.right + dx, r.bottom + dy);
            text_ex(hdc, txt, &sh, self.fonts.label, halo, DT_LEFT | DT_SINGLELINE | DT_VCENTER, self.s(2).max(1));
        }
        text_ex(hdc, txt, &r, self.fonts.label, INK2(), DT_LEFT | DT_SINGLELINE | DT_VCENTER, self.s(2).max(1));
        // волосяная линия до правого края
        let tw = text_width(hdc, txt, self.fonts.label) + txt.chars().count() as i32 * self.s(2).max(1);
        fill(hdc, &rect(r.left + tw + self.s(10), (r.top + r.bottom) / 2, r.right, (r.top + r.bottom) / 2 + 1), LINE());
    }

    unsafe fn option(&self, hdc: HDC, id: u32, r: &RECT, txt: &str, selected: bool, f: HFONT) {
        let hov = self.hover == id;
        let prs = self.pressed == id;
        let (bg, fg, sh) = if prs {
            (if dark() { rgb(24, 29, 39) } else { rgb(232, 238, 247) }, INK(), 0)
        } else if selected {
            (SEL(), SEL_TEXT(), self.s(2))
        } else if hov {
            (CARD_HOVER(), INK(), self.s(2))
        } else {
            (CARD(), INK(), self.s(2))
        };
        card(hdc, r, bg, if selected && !prs { SEL() } else { LINE() }, sh);
        if prs {
            let rr = rect(r.left + 1, r.top + 1, r.right - 1, r.bottom - 1);
            let crad = (((rr.right - rr.left).min(rr.bottom - rr.top)) * 3 / 10).clamp(8, 18) - 1;
            frame_round(hdc, &rr, INK3(), 1, crad);
        }
        text(hdc, txt, r, f, fg, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        if selected && !prs {
            self.glow(r, 8, GLOW(), if dark() { 0.22 } else { 0.12 });
        }
    }

    /// Округлённый «нажатый» кадр поверх кнопки (как в option()): тонкая кайма внутри скругления.
    unsafe fn prs_frame(&self, hdc: HDC, r: &RECT) {
        let rr = rect(r.left + 1, r.top + 1, r.right - 1, r.bottom - 1);
        let crad = (((rr.right - rr.left).min(rr.bottom - rr.top)) * 3 / 10).clamp(8, 18) - 1;
        frame_round(hdc, &rr, INK3(), 1, crad);
    }

    /// Запомнить свечение вокруг прямоугольника (рисуется после всего, только на фоне-бумаге).
    fn glow(&self, r: &RECT, rad: i32, c: u32, k: f32) {
        self.glows.borrow_mut().push((*r, self.s(rad), c, k));
    }

    /// Картинки поверх GDI: аватарка, иконка игры, пример прицела.
    unsafe fn draw_images(&self, px: &mut Px) {
        if self.rbx_card() && self.side_compact && !self.side_hidden() {
            let g = self.side_game_rect();
            if let Some(a) = &self.avatar_px {
                px.image(a, (g.left + g.right - a.w) / 2, (g.top + g.bottom - a.h) / 2, true);
            }
        } else if self.rbx_card() && !self.side_hidden() {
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
        if self.tab == TAB_AI && self.ai_view == 0 {
            if self.side_hidden() {
                if let Some(lv) = montage::LIVE.lock().ok().and_then(|g| g.clone()) {
                    let p = self.ai_prev_rect();
                    let hh = self.s(46);
                    let prev = self.ai_prev_live_prev(p, hh);
                    if !lv.sheet.is_empty() {
                        let ins = self.s(2);
                        for (k, (img, _)) in lv.sheet.iter().enumerate().take(8) {
                            let c = self.ai_prev_live_cell(prev, k);
                            let c = rect(c.left, c.top, c.right, c.bottom - self.s(16));
                            let im = img.fit(c.right - c.left - ins * 2, c.bottom - c.top - ins * 2);
                            if im.w > 0 {
                                px.image(&im, (c.left + c.right - im.w) / 2, (c.top + c.bottom - im.h) / 2, false);
                            }
                        }
                    } else if let Some(img) = &lv.frame {
                        let im = img.fit(prev.right - prev.left, prev.bottom - prev.top);
                        if im.w > 0 {
                            px.image(&im, (prev.left + prev.right - im.w) / 2, (prev.top + prev.bottom - im.h) / 2, false);
                        }
                    }
                }
            }
            if let Some(lv) = montage::LIVE.lock().ok().and_then(|g| g.clone()) {
                if !lv.sheet.is_empty() && !self.side_hidden() {
                    let ins = self.s(2);
                    for (k, (img, _)) in lv.sheet.iter().enumerate().take(8) {
                        let c = self.ai_live_cell(k);
                        // снизу клетки — полоска с тем, что ИИ увидел
                        let c = rect(c.left, c.top, c.right, c.bottom - self.s(16));
                        let im = img.fit(c.right - c.left - ins * 2, c.bottom - c.top - ins * 2);
                        if im.w > 0 {
                            px.image(&im, (c.left + c.right - im.w) / 2, (c.top + c.bottom - im.h) / 2, false);
                        }
                    }
                } else if let Some(img) = &lv.frame {
                    if !self.side_hidden() {
                        let pb = self.ai_live_prev();
                        let im = img.fit(pb.right - pb.left, pb.bottom - pb.top);
                        if im.w > 0 {
                            px.image(&im, (pb.left + pb.right - im.w) / 2, (pb.top + pb.bottom - im.h) / 2, false);
                        }
                    }
                }
            }
        }
        if self.tab == TAB_REC && self.rec_view == 0 {
            let sc = self.rec_scroll_vis();
            for (i, p) in self.rec_files.iter().skip(sc).take(self.rec_n()).enumerate() {
                let th = self.rec_thumb_rect(i);
                if let Some(img) = thumbs::get(p).and_then(|i| i.img) {
                    let im = img.fit(th.right - th.left, th.bottom - th.top);
                    if im.w > 0 {
                        px.image(&im, (th.left + th.right - im.w) / 2, (th.top + th.bottom - im.h) / 2, false);
                    }
                }
            }
        }
        if self.tab == TAB_REC && self.rec_view == 2 {
            if let Some(p) = &self.sh_path {
                let th = self.sh_prev_rect();
                if let Some(img) = thumbs::get(p).and_then(|i| i.img) {
                    let im = img.fit(th.right - th.left, th.bottom - th.top);
                    if im.w > 0 {
                        px.image(&im, (th.left + th.right - im.w) / 2, (th.top + th.bottom - im.h) / 2, false);
                    }
                }
            }
        }
        if self.tab == TAB_REC && self.rec_view == 1 {
            if let Some(img) = &self.ed_img {
                let pr = self.ed_prev_rect();
                let (bw, bh) = (pr.right - pr.left - self.s(4), pr.bottom - pr.top - self.s(4));
                // кадры плеера уже нужного размера — не пересчитываем (60 раз в секунду)
                let fitted = if img.w <= bw && img.h <= bh { None } else { Some(img.fit(bw, bh)) };
                let im = fitted.as_ref().unwrap_or(img);
                if im.w > 0 {
                    px.image(im, (pr.left + pr.right - im.w) / 2, (pr.top + pr.bottom - im.h) / 2, false);
                }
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
        let bgc = if self.pressed == id {
            if dark() { rgb(24, 29, 39) } else { rgb(232, 238, 247) }
        } else if self.hover == id {
            CARD_HOVER()
        } else {
            CARD()
        };
        card(hdc, &bx, bgc, INK(), 0);
        if on {
            check_mark(hdc, &bx, INK(), self.s(2).max(2));
        }
        let tr = rect(r.left + bs + self.s(10), r.top, r.right, r.bottom);
        text(hdc, txt, &tr, self.fonts.body, INK(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
    }

    unsafe fn note(&self, hdc: HDC, txt: &str, y: i32, h: i32) {
        let r = self.row(y, h);
        text(hdc, txt, &r, self.fonts.small, INK2(), DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);
    }

    /// Боковая панель: вкладки-карточки, карточка игры, пунктир-разделитель.
    unsafe fn draw_tabs(&self, hdc: HDC) {
        let f = &self.fonts;
        let compact = self.side_compact;
        // плавающая панель: одна тёплая карточка, на ней все разделы
        let panel = rect(self.s(6), self.s(HEADER + 2), self.s(self.sb() - 6), self.s(self.lh - 44));
        card(hdc, &panel, CARD(), LINE(), 1);
        for (i, (name, cap)) in TAB_NAMES.iter().enumerate() {
            if self.tab_hidden(i) {
                continue;
            }
            let r = self.tab_rect(i);
            let id = Self::tab_id(i);
            let sel = self.tab as usize == i;
            let hov = self.hover == id;
            let (fg, fg2) = if sel { (SEL_TEXT(), SEL_SUB()) } else { (INK(), INK2()) };
            if sel {
                card(hdc, &r, SEL(), SEL(), 0);
                self.glow(&r, 14, GLOW(), if dark() { 0.42 } else { 0.3 });
            } else if self.pressed == id {
                card(hdc, &r, if dark() { rgb(24, 29, 39) } else { rgb(232, 238, 247) }, LINE(), 0);
            } else if hov {
                card(hdc, &r, CARD_HOVER(), INK2(), self.s(2));
            } else {
                card(hdc, &r, CARD(), LINE(), self.s(2));
            }
            let (icx, icy, isize_) = if compact {
                ((r.left + r.right) / 2, (r.top + r.bottom) / 2, self.s(18))
            } else {
                (r.left + self.s(19), (r.top + r.bottom) / 2, self.s(19))
            };
            if sel {
                let cy0 = (r.top + r.bottom) / 2;
                let bar = rect(r.left + self.s(1), cy0 - self.s(11), r.left + self.s(5), cy0 + self.s(11));
                card(hdc, &bar, SEL_HOVER(), SEL_HOVER(), 0);
            }
            if let Some(name) = icons::tab_name(i) {
                self.icon_reqs.borrow_mut().push((icx, icy, name, sel, isize_));
            }
            let pad = self.s(42);
            let t1 = rect(r.left + pad, r.top + self.s(3), r.right - self.s(8), r.top + self.s(21));
            text(hdc, name, &t1, f.body_b, fg, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            let t2 = rect(r.left + pad, r.top + self.s(19), r.right - self.s(8), r.bottom - self.s(2));
            text(hdc, cap, &t2, f.small, fg2, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        }

        // карточка «какая игра запущена»
        let gr = self.side_game_rect();
        if compact {
            if self.rbx_card() {
                self.draw_rbx_avatar(hdc, &gr);
            } else {
                let found = !self.game.name.is_empty();
                let cy = (gr.top + gr.bottom) / 2;
                disc(hdc, (gr.left + gr.right) / 2, cy, self.s(6), if found { GREEN } else { LINE() }, if found { rgb(25, 80, 40) } else { INK3() });
            }
        } else if self.rbx_card() {
            self.draw_rbx_card(hdc, &gr);
        } else {
            self.draw_game_line(hdc, &gr);
        }

        // круглая кнопка «‹ / ›» на правом краю меню (диск, всегда круглая)
        let cr = self.side_collapse_rect();
        let hov = self.hover == SIDETAB;
        let prs = self.pressed == SIDETAB;
        let (ccx, ccy) = ((cr.left + cr.right) / 2, (cr.top + cr.bottom) / 2);
        let rad = (cr.right - cr.left) / 2;
        if prs {
            disc(hdc, ccx, ccy, rad, if dark() { rgb(24, 29, 39) } else { rgb(232, 238, 247) }, LINE());
        } else if hov {
            disc(hdc, ccx, ccy, rad, SEL(), SEL());
            self.glow(&cr, 10, GLOW(), 0.45);
        } else {
            disc(hdc, ccx, ccy, rad, CARD(), LINE());
        }
        let d = self.s(4);
        let dir: i32 = if compact { -1 } else { 1 };
        let pen = CreatePen(PS_SOLID, self.s(2).max(2), if hov { SEL_TEXT() } else { INK() });
        let op = SelectObject(hdc, pen);
        let pts = [
            POINT { x: ccx + dir * d / 2, y: ccy - d },
            POINT { x: ccx - dir * d / 2, y: ccy },
            POINT { x: ccx + dir * d / 2, y: ccy + d },
        ];
        Polyline(hdc, pts.as_ptr(), 3);
        SelectObject(hdc, op);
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
        card(hdc, gr, if hp || hg { CARD_HOVER() } else { CARD() }, if hp || hg { INK3() } else { LINE() }, self.s(2));
        let open = self.tab == TAB_RBX;
        self.glow(gr, if open { 16 } else { 12 }, if i.in_game { GREEN } else { GLOW() }, if open { 0.45 } else if dark() { 0.30 } else { 0.16 });
        // аватарка: круг-подложка + статус-точка в углу (картинка рисуется потом поверх)
        let ax = gr.left + self.s(10);
        let ay = gr.top + self.s(6);
        let ad = self.s(40);
        disc(hdc, ax + ad / 2, ay + ad / 2, ad / 2 + self.s(1), CARD_HOVER(), if i.in_game { GREEN } else { LINE() });
        if self.avatar_px.is_none() {
            let r = rect(ax, ay, ax + ad, ay + ad);
            let ch: String = i.display.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_else(|| "R".into());
            text(hdc, &ch, &r, f.body_b, INK2(), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        }
        // статус «в игре / в меню» — точка на самом аватаре, как в Discord
        let sd = self.s(6);
        disc(hdc, ax + ad - self.s(2), ay + ad - self.s(2), sd, if i.in_game { GREEN } else { AMBER }, CARD());
        let tx = ax + ad + self.s(9);
        let name = if !i.display.is_empty() {
            i.display.clone()
        } else if i.user_id != 0 {
            "Профиль Roblox".to_string()
        } else {
            "Roblox".to_string()
        };
        text(hdc, &name, &rect(tx, gr.top + self.s(5), gr.right - self.s(6), gr.top + self.s(24)), f.body_b, INK(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        let sub = if i.user_id == 0 {
            "профиль не найден".to_string()
        } else if i.user_name.is_empty() {
            "открыть профиль ›".to_string()
        } else {
            format!("@{} · профиль ›", i.user_name)
        };
        text(hdc, &sub, &rect(tx, gr.top + self.s(24), gr.right - self.s(6), gr.top + self.s(41)), f.small, if hp { INK() } else { INK2() }, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        // тонкая линия-разделитель (без пунктира)
        fill(hdc, &rect(gr.left + self.s(10), gr.top + self.s(51), gr.right - self.s(10), gr.top + self.s(52)), LINE());
        // игра
        let gx = gr.left + self.s(10);
        let gy = gr.top + self.s(57);
        let gd = self.s(28);
        if i.in_game {
            // чип игры: скруглённая плитка с иконкой + «N играют»
            if self.icon_px.is_none() {
                card(hdc, &rect(gx, gy, gx + gd, gy + gd), CARD_HOVER(), LINE(), 0);
                text(hdc, "▶", &rect(gx, gy, gx + gd, gy + gd), f.small, INK2(), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            }
            let tx = gx + gd + self.s(8);
            let gname = if i.game_name.is_empty() { "Загружаю игру…".to_string() } else { i.game_name.clone() };
            text(hdc, &gname, &rect(tx, gy - self.s(2), gr.right - self.s(16), gy + self.s(15)), f.body_b, INK(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            let online = if i.playing > 0 {
                format!("{} {} · открыть ›", group(i.playing), plural(i.playing, "играет", "играют", "играют"))
            } else {
                "открыть игру ›".to_string()
            };
            text(hdc, &online, &rect(tx, gy + self.s(14), gr.right - self.s(16), gy + self.s(30)), f.small, if hg { INK() } else { INK2() }, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        } else {
            // не в игре: янтарная точка + «в лобби» — спокойное состояние
            disc(hdc, gx + self.s(5), gy + gd / 2, self.s(4), AMBER, rgb(150, 106, 8));
            text(hdc, "Roblox открыт · в лобби", &rect(gx + self.s(17), gy, gr.right - self.s(6), gy + gd), f.small, INK2(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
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
        if self.click_view == 1 {
            self.draw_keys(hdc);
            return;
        }
        if self.click_view == 2 {
            self.draw_afk(hdc);
            return;
        }
        if self.click_view == 3 {
            self.draw_macro(hdc);
            return;
        }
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
        if self.capturing && self.cap_target == 0 {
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
        let hint = if self.capturing && self.cap_target == 0 {
            "Нажмите любую клавишу или боковую кнопку мыши. Esc — отмена.".to_string()
        } else if lmb {
            format!("Включи ({hk} или нажми «ВЫКЛ» вверху справа), потом держи ЛКМ — кликает. Отпустил — стоп.")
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
            "Игровые клики — нажатие и отпускание с паузой, как живой палец: Roblox их точно видит (до ~25/с; \
             «Турбо» — до ~60/с, если в игре 120+ FPS). Без них 1 мс — до ~1000/с, но игры столько не принимают."
        } else {
            "Без игровых кликов: 1 мс — до ~1000 кликов в секунду (для кликер-сайтов и программ). \
             Игры столько не принимают — для Roblox включи «Игровые клики»."
        };
        self.note(hdc, note, 504, 40);

        // ---- клики на клавишах: строка-кнопка на свою страницу ----
        let kr = self.kb_view_rect();
        let hov = self.hover == KB_VIEW;
        card(hdc, &kr, if hov { CARD_HOVER() } else { CARD() }, INK3(), self.s(2));
        let on = keyclick::ON.load(Relaxed) && self.kb.iter().any(|b| b.vk != 0);
        let dx = kr.left + self.s(12);
        disc(hdc, dx + self.s(5), (kr.top + kr.bottom) / 2, self.s(5), if on { GREEN } else { LINE() }, INK2());
        let t1 = rect(dx + self.s(16), kr.top, kr.right - self.s(56), kr.bottom);
        text(hdc, "Клики на клавишах", &t1, f.body_b, INK(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        let t3 = rect(kr.right - self.s(56), kr.top, kr.right - self.s(8), kr.bottom);
        text(hdc, if on { "вкл ›" } else { "выкл ›" }, &t3, f.small, if hov { INK() } else { INK2() }, DT_RIGHT | DT_VCENTER | DT_SINGLELINE);
        // AFK: таймер старта и «экран не гаснет» — страница
        let kr = self.afk_view_rect();
        let hov = self.hover == AFK_VIEW;
        card(hdc, &kr, if hov { CARD_HOVER() } else { CARD() }, INK3(), self.s(2));
        let dx = kr.left + self.s(12);
        let dsec = self.settings.x("afk_delay").parse::<u32>().unwrap_or(0);
        let scr = self.settings.x("afk_screen") != "0";
        let dim = |v: u32| {
            if v == 0 { "сразу".to_string() } else if v % 60 == 0 { format!("{} мин", v / 60) } else { format!("{v} с") }
        };
        let color = if scr { GREEN } else { LINE() };
        disc(hdc, dx + self.s(5), (kr.top + kr.bottom) / 2, self.s(5), color, INK2());
        let t1 = rect(dx + self.s(16), kr.top, kr.right - self.s(72), kr.bottom);
        text(hdc, "AFK и экран", &t1, f.body_b, INK(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        let t3 = rect(kr.right - self.s(64), kr.top, kr.right - self.s(8), kr.bottom);
        let afk_lbl = format!("{} ›", dim(dsec));
        text(hdc, &afk_lbl, &t3, f.small, if hov { INK() } else { INK2() }, DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        // запись мыши: третья карточка в ряду
        let kr = self.mac_view_rect();
        let hov = self.hover == MAC_VIEW;
        card(hdc, &kr, if hov { CARD_HOVER() } else { CARD() }, INK3(), self.s(2));
        let dx = kr.left + self.s(12);
        let n = macrorec::count();
        let recording = macrorec::recording();
        let playing = macrorec::playing();
        disc(hdc, dx + self.s(5), (kr.top + kr.bottom) / 2, self.s(5), if playing || recording { RED } else if n > 0 { GREEN } else { LINE() }, INK2());
        let t1 = rect(dx + self.s(16), kr.top, kr.right - self.s(64), kr.bottom);
        text(hdc, "Запись мыши", &t1, f.body_b, INK(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        let t3 = rect(kr.right - self.s(56), kr.top, kr.right - self.s(8), kr.bottom);
        let mac_lbl = if playing { "идёт ›".to_string() } else if n > 0 { format!("{n} ›") } else { "›".to_string() };
        text(hdc, &mac_lbl, &t3, f.small, if hov { INK() } else { INK2() }, DT_RIGHT | DT_VCENTER | DT_SINGLELINE);
    }

    /// Страница «AFK / экран не гаснет»: таймер старта и запрет гашения экрана, пока автокликер включён.
    unsafe fn draw_afk(&self, hdc: HDC) {
        let f = &self.fonts;
        self.label(hdc, "AFK / ЭКРАН НЕ ГАСНЕТ", 96);
        self.option(hdc, KB_BACK, &self.kb_back_rect(), "‹  Назад к кликеру", false, f.small);
        let run = SHARED.running.load(Relaxed);
        let dsec = self.settings.x("afk_delay").parse::<u32>().unwrap_or(0);
        let dim = |v: u32| {
            if v == 0 { "сразу".to_string() } else if v % 60 == 0 { format!("{} мин", v / 60) } else { format!("{v} с") }
        };
        // живой статус (если идёт, но клик не проходит — пишем ПОЧЕМУ)
        let why = if run && clicker::wait_left_ms() == 0 { Some(filter::check()) } else { None };
        let (dot, l1, l2) = if run {
            let left = clicker::wait_left_ms();
            if left > 0 {
                (GREEN, format!("Ждём: первый клик через {:.0} с…", (left as f64 / 1000.0).ceil()),
                 "Экран не гаснет. F6 — отменить таймер и выключить.".to_string())
            } else if SHARED.trigger.load(Relaxed) != TRIGGER_TOGGLE {
                (RED, "Включено, но режим не для AFK.".to_string(),
                 "Нажми «Вкл / выкл» в жёлтой полосе ниже.".to_string())
            } else if crate::macrorec::playing() {
                (rgb(217, 119, 6), "Макрос играет — автокликер ждёт.".to_string(),
                 "Клики пойдут сами, когда остановишь макрос (F10). F6 — стоп всем.".to_string())
            } else if matches!(&why, Some(filter::Why::Ours)) {
                (RED, "Пауза: активно окно самого автокликера.".to_string(),
                 "Сделай активным окно игры — клики пойдут сами. F6 — стоп.".to_string())
            } else if let Some(filter::Why::Other(n)) = &why {
                let txt = if n.is_empty() { "Пауза: «только в игре», а активно другое окно.".to_string() } else { format!("Пауза: «только в игре», а сейчас {n}.") };
                (RED, txt, "Открой игру или отключи «Только в игре» на вкладке «Где». F6 — стоп.".to_string())
            } else if matches!(&why, Some(filter::Why::Cursor)) {
                (RED, "Пауза: виден курсор (открыто меню).".to_string(),
                 "Сними «Только скрытый курсор» на вкладке «Где» или закрой меню. F6 — стоп.".to_string())
            } else {
                (GREEN, "AFK идёт: кликает.".to_string(),
                 "Экран не гаснет. F6 — стоп, всё как до включения.".to_string())
            }
        } else {
            (LINE(), "Автокликер выключен.".to_string(),
             format!("F6 включит — {}. Для ухода нужен режим «Вкл / выкл» (вкладка «Кликер»).",
                     if dsec == 0 { "клики пойдут сразу".to_string() } else { format!("первый клик — через {}", dim(dsec)) }))
        };
        let sr = self.row(128, 52);
        card(hdc, &sr, CARD(), INK3(), self.s(2));
        disc(hdc, sr.left + self.s(16), (sr.top + sr.bottom) / 2, self.s(6), dot, INK2());
        let tr1 = rect(sr.left + self.s(30), sr.top + self.s(2), sr.right - self.s(10), sr.top + self.s(28));
        let tr2 = rect(sr.left + self.s(30), sr.top + self.s(24), sr.right - self.s(10), sr.bottom - self.s(2));
        text(hdc, &l1, &tr1, f.body_b, INK(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        text(hdc, &l2, &tr2, f.small, INK2(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        // строка «Режим» — ловушка №1: в «Держу ЛКМ» уходишь, а кликов нет
        let trig = SHARED.trigger.load(Relaxed);
        if trig != TRIGGER_TOGGLE {
            let warn = rgb(124, 84, 6);
            let tr = self.afk_trigger_rect();
            card(hdc, &tr, rgb(255, 243, 210), rgb(217, 160, 40), self.s(2));
            let trig_name = if trig == TRIGGER_LMB { "Держу ЛКМ" } else { "Держу клавишу" };
            let t1 = rect(tr.left + self.s(12), tr.top, self.afk_toggle_rect().left - self.s(8), tr.bottom);
            text(hdc, &format!("Режим «{trig_name}» — AFK так не работает (нужна зажатая кнопка)"), &t1, f.small, warn, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            self.option(hdc, AFK_TOGGLE, &self.afk_toggle_rect(), "Вкл / выкл", false, f.small);
        } else {
            let t1 = self.row(190, 28);
            text(hdc, "✓ Режим «Вкл / выкл» — хорошо для AFK", &t1, f.small, GREEN, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
        }
        // таймер старта
        self.label(hdc, "НАЧАТЬ ЧЕРЕЗ (ПОСЛЕ F6)", 240);
        let cur = dsec;
        for (i, v) in AFK_DELAYS.iter().enumerate() {
            let lbl = match v {
                0 => "Сразу".to_string(),
                5 | 10 | 30 => format!("{v} с"),
                _ => format!("{} мин", v / 60),
            };
            self.option(hdc, AFK_DELAY0 + i as u32, &self.afk_delay_rect(i), &lbl, cur == *v, f.body);
        }
        // экран
        self.label(hdc, "ЭКРАН", 314);
        let scr = self.settings.x("afk_screen") != "0";
        self.checkbox(hdc, AFK_SCREEN, &self.afk_screen_rect(), "Не давать экрану гаснуть (и пока ждём первого клика)", scr);
        let interval = SHARED.interval_ms.load(Relaxed);
        self.note(
            hdc,
            &format!("Как пользоваться: режим — «Вкл / выкл» (кнопка выше), «Игровые клики» — для Roblox, таймер — вот здесь, и уходи. \
                     F6 где угодно включает и выключает; F6 на ноутбуке может быть Fn+F6 — то же самое. Сейчас: интервал — каждые {interval} мс. \
                     «Только в игре» и «Только скрытый курсор» на вкладке «Где» тоже останавливают клики — если что-то не идёт, красная надпись выше скажет почему."),
            376,
            76,
        );
    }

    /// Страница «Запись мыши»: куда кликаем — и повтор по кругу (макрос).
    unsafe fn draw_macro(&self, hdc: HDC) {
        let f = &self.fonts;
        self.label(hdc, "ЗАПИСЬ МЫШИ · МАКРОС", 96);
        self.option(hdc, KB_BACK, &self.kb_back_rect(), "‹  Назад к кликеру", false, f.small);
        let n = macrorec::count();
        let rec_on = macrorec::recording();
        let play_on = macrorec::playing();
        let (dot, l1, l2) = if rec_on {
            (RED, "● Записывается…".to_string(),
             format!("Событий: {n}. «Остановить запись» сохраняет макрос. F6 тоже останавливает."))
        } else if play_on {
            (GREEN, format!("▶  Проигрывается по кругу ({n})"),
             "Курсор повторяет путь и жмёт кнопки. F10 или F6 — стоп.".to_string())
        } else if n > 0 {
            let secs = macrorec::total_ms() as f64 / 1000.0;
            let secs = format!("{secs:.1}").replace('.', ",");
            (GREEN, format!("Макрос готов: {n} событий · ~{secs} с"),
             "«Проиграть» или F10 — по кругу, пока не остановишь.".to_string())
        } else {
            (LINE(), "Макрос пуст.".to_string(),
             "«● Записать» → кликай по игре/программе → «Остановить запись».".to_string())
        };
        let sr = self.row(128, 52);
        card(hdc, &sr, CARD(), INK3(), self.s(2));
        disc(hdc, sr.left + self.s(16), (sr.top + sr.bottom) / 2, self.s(6), dot, INK2());
        let tr1 = rect(sr.left + self.s(30), sr.top + self.s(2), sr.right - self.s(10), sr.top + self.s(28));
        let tr2 = rect(sr.left + self.s(30), sr.top + self.s(24), sr.right - self.s(10), sr.bottom - self.s(2));
        text(hdc, &l1, &tr1, f.body_b, INK(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        text(hdc, &l2, &tr2, f.small, INK2(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        // кнопки
        let rec_lbl = if rec_on { "■  Остановить запись (сохранить)" } else { "●  Записать макрос" };
        self.action_btn(hdc, MAC_REC, &self.mac_rec_rect(), rec_lbl, rec_on);
        if play_on {
            self.action_btn(hdc, MAC_PLAY, &self.mac_play_rect(), "■  Остановить", true);
        } else if n > 0 {
            let lbl = format!("▶  Проиграть по кругу ({n})");
            self.action_btn(hdc, MAC_PLAY, &self.mac_play_rect(), &lbl, false);
        } else {
            let mr = self.mac_play_rect();
            card(hdc, &mr, if self.hover == MAC_PLAY { CARD_HOVER() } else { CARD() }, LINE(), self.s(2));
            text(hdc, "▶  Проиграть (макрос пуст)", &mr, f.body, INK3(), DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        }
        if n > 0 && !rec_on {
            self.option(hdc, MAC_CLR, &self.mac_clr_rect(), "Стереть макрос", false, f.small);
        }
        self.note(
            hdc,
            "F10 — старт/стоп проигрывания по кругу. F6 — всё стоп: автокликер, макрос, запись макроса. \
             Пишутся движения курсора и нажатия кнопок — проигрывание идёт плавно, как рукой. \
             Лимит: до 1500 событий (≈2–4 мин записи), разрыв дольше 30 с сжимается до 30 с. \
             Координаты фиксированные — окно игры не двигай. Клики по самому автокликеру не пишутся. \
             Если камера по центру (shift-lock) — курсор всегда в центре, позиционный макрос там бесполезен.",
            332,
            92,
        );
    }

    /// Страница «Клики на клавишах»: клавиша → кнопка мыши + задержка в мс.
    unsafe fn draw_keys(&self, hdc: HDC) {
        let f = &self.fonts;
        self.label(hdc, "КЛИКИ НА КЛАВИШАХ", 96);
        self.option(hdc, KB_BACK, &self.kb_back_rect(), "‹  Назад к кликеру", false, f.small);
        let on = keyclick::ON.load(Relaxed);
        self.checkbox(hdc, KB_ON, &self.kb_on_rect(), "Включено: держу клавишу — программа сама жмёт её снова и снова", on);
        self.note(
            hdc,
            "«Клавиша» — держишь, а программа сама быстро нажимает её с твоей задержкой: прыжки на пробеле, наклоны на Q / E — \
             больше не надо долбить самому. «ЛКМ» / «ПКМ» — вместо этого кликает мышью, пока держишь клавишу.",
            156,
            40,
        );
        // общий запуск: держишь ПКМ (или свою кнопку) — работают ВСЕ клавиши из списка
        let tvk = keyclick::TRIGGER.load(Relaxed);
        let lr = self.r(CX, 206, 168, 34);
        text(hdc, "Все клавиши, пока держу:", &lr, f.small, INK2(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        self.option(hdc, KB_TRIG0, &self.kb_trig_rect(0), "Ничего", tvk == 0, f.small);
        self.option(hdc, KB_TRIG0 + 1, &self.kb_trig_rect(1), "ПКМ", tvk == 2, f.small);
        let ct = if self.capturing && self.cap_target == 20 {
            "Нажми кнопку…".to_string()
        } else if tvk != 0 && tvk != 2 {
            format!("Держу: {}", keys::name(tvk))
        } else {
            "Своя кнопка…".to_string()
        };
        self.option(hdc, KB_TRIG0 + 2, &self.kb_trig_rect(2), &ct, tvk != 0 && tvk != 2, f.small);
        if tvk != 0 {
            let g = keyclick::GROUP.load(Relaxed);
            self.option(hdc, KB_GRP0, &self.kb_grp_rect(0), "Все разом", g == 0, f.small);
            self.option(hdc, KB_GRP0 + 1, &self.kb_grp_rect(1), "По очереди", g == 1, f.small);
        } else {
            let a = self.kb_grp_rect(0);
            let b = self.kb_grp_rect(1);
            let r = rect(a.left, a.top, b.right, a.bottom);
            dashed(hdc, &r, LINE());
            text(hdc, "каждая — от своей клавиши", &r, f.small, INK3(), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        }
        let active = keyclick::ACTIVE.load(Relaxed);
        let gc = SHARED.game_clicks.load(Relaxed);
        let cap = if SHARED.turbo.load(Relaxed) { 60.0 } else { 25.0 };
        for (i, b) in self.kb.iter().enumerate() {
            let kr = self.kb_key_rect(i);
            if self.capturing && self.cap_target == 10 + i as u8 {
                card(hdc, &kr, CARD_HOVER(), RED, self.s(2));
                text(hdc, "Нажми клавишу…", &kr, f.body_b, RED, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            } else {
                let live = on && b.vk != 0 && b.vk == active;
                let bg = if self.hover == KB_KEY0 + i as u32 { CARD_HOVER() } else { CARD() };
                card(hdc, &kr, bg, if live { RED } else { INK() }, self.s(3));
                if live {
                    self.glow(&kr, 10, RED, if dark() { 0.3 } else { 0.16 });
                }
                let (t, c) = if b.vk == 0 { ("нажми, чтобы задать".to_string(), INK3()) } else { (keys::name(b.vk), INK()) };
                let fnt = if b.vk == 0 { f.small } else { f.body_b };
                text(hdc, &t, &kr, fnt, c, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            }
            for (j, t) in ["Клавиша", "ЛКМ", "ПКМ"].iter().enumerate() {
                let sel = b.button == KB_ACTS[j];
                self.option(hdc, KB_BTN0 + (i * 3 + j) as u32, &self.kb_btn_rect(i, j), t, sel, f.body);
            }
            let mr = self.kb_ms_rect(i);
            card(hdc, &mr, CARD(), INK(), self.s(3));
            let unit = rect(mr.right - self.s(40), mr.top, mr.right - self.s(10), mr.bottom);
            text(hdc, "мс", &unit, f.body_b, INK2(), DT_RIGHT | DT_VCENTER | DT_SINGLELINE);
            let per = 1000.0 / b.ms.max(1) as f64;
            let rate = if per >= 10.0 { format!("{}", per.round() as u64) } else { format!("{:.1}", per).replace('.', ",") };
            let key_mode = b.button == keyclick::KEY;
            let info = if (gc || key_mode) && per > cap {
                format!("≈ {rate}/с (игра — до ~{})", cap as u32)
            } else {
                format!("≈ {rate} {}/с", if key_mode { "нажатий" } else { "кликов" })
            };
            text(hdc, &info, &self.kb_rate_rect(i), f.small, INK2(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            self.option(hdc, KB_DEL0 + i as u32, &self.kb_del_rect(i), "×", false, f.body_b);
        }
        let n = self.kb.len();
        if n < keyclick::MAX {
            let t = if n == 0 { "+  Добавить первую клавишу" } else { "+  Добавить клавишу" };
            self.action_btn(hdc, KB_ADD, &self.kb_add_rect(), t, n == 0);
        }
        let status = if !self.kb_msg.is_empty() {
            self.kb_msg.clone()
        } else if n == 0 {
            "Нажми «Добавить», потом нужную клавишу (например, пробел), и впиши задержку в мс.".to_string()
        } else if !keyclick::HOOK_OK.load(Relaxed) && self.kb.iter().any(|b| b.button == keyclick::KEY) {
            "Windows не дала следить за клавиатурой — режим «Клавиша» не работает (ЛКМ / ПКМ работают).".to_string()
        } else if !on {
            "Выключено — поставь галочку сверху.".to_string()
        } else if keyclick::chat_open() {
            "Пауза: открыт чат («/»). Enter, Esc или клик мышью — и снова работает.".to_string()
        } else if active != 0 {
            let c = keyclick::CLICKS.load(Relaxed);
            format!("Работает: держишь {} · всего {} {}", keys::name(active), group(c), plural(c, "нажатие", "нажатия", "нажатий"))
        } else {
            match keyclick::TRIGGER.load(Relaxed) {
                0 => "Готово: держи назначенную клавишу в игре.".to_string(),
                2 => "Готово: держи клавишу — или ПКМ, тогда работают все сразу.".to_string(),
                t => format!("Готово: держи клавишу — или {}, тогда работают все сразу.", keys::name(t)),
            }
        };
        let sr = self.row(518, 20);
        let sc = if active != 0 && on { RED } else { INK() };
        text(hdc, &status, &sr, f.body_b, sc, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        self.note(
            hdc,
            "Отпустил клавишу — сразу стоп. Пока пишешь в чат (открыл «/»), повтор на паузе — буквы не задвоятся. Работает, \
             даже когда кликер выключен, но не в окне автокликера; «Только в игре» и пауза при видимом курсоре (вкладка «Где») \
             действуют и здесь. Игра видит нажатие, если оно длится хотя бы кадр: обычно до ~25 в секунду («Турбо» — до ~60).",
            544,
            50,
        );
    }

    /// Передать список потоку, сохранить; refill — заново заполнить и расставить поля «мс».
    unsafe fn kb_apply(&mut self, refill: bool) {
        keyclick::set(&self.kb);
        let s = keyclick::format(&self.kb);
        self.settings.set_x("kb2", if s.is_empty() { "-" } else { &s });
        self.settings.set_x("kb", "");
        self.save();
        if refill {
            self.kb_fill();
            self.place_edit();
        }
    }

    unsafe fn kb_fill(&self) {
        for (i, e) in self.kb_edits.iter().enumerate() {
            let v = self.kb.get(i).map(|b| b.ms.to_string()).unwrap_or_default();
            let w = wide(&v);
            SetWindowTextW(*e, w.as_ptr());
        }
    }

    unsafe fn kb_capture(&mut self, i: usize) {
        if self.capturing {
            self.stop_capture();
        }
        self.kb_msg.clear();
        self.start_capture();
        self.cap_target = 10 + i as u8;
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

        // кружок-индикатор
        let ir = self.ind_rect();
        self.checkbox(hdc, IND, &ir, "Кружок в правом нижнем углу экрана", self.settings.indicator);
        let tw = text_width(hdc, "Кружок в правом нижнем углу экрана", f.body);
        let cy = (ir.top + ir.bottom) / 2;
        let x0 = ir.left + self.s(28) + tw + self.s(12);
        if x0 + self.s(30) < ir.right {
            disc(hdc, x0 + self.s(5), cy, self.s(5), RED, rgb(48, 72, 128));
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
        let prs = self.pressed == id;
        let bg = match (accent, hov, prs) {
            (true, _, true) => RED_HOVER,
            (true, false, _) => RED,
            (true, true, _) => RED_HOVER,
            (false, false, false) => SEL(),
            (false, true, false) => SEL_HOVER(),
            (false, _, true) => SEL_HOVER(),
        };
        card(hdc, r, bg, bg, self.s(2));
        if prs {
            let rr = rect(r.left + 1, r.top + 1, r.right - 1, r.bottom - 1);
            let crad = (((rr.right - rr.left).min(rr.bottom - rr.top)) * 3 / 10).clamp(8, 18) - 1;
            frame_round(hdc, &rr, SEL_SUB(), 1, crad);
        }
        if accent && !prs {
            self.glow(r, 10, RED, if dark() { 0.3 } else { 0.16 });
        }
        let fg = if accent { rgb(248, 250, 255) } else { SEL_TEXT() };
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
            ("Фильтр цветов поверх всего экрана, почти не грузит видеокарту.", INK2())
        };
        let note_r = rect(self.cl(), self.y(148), self.cr() - self.s(248), self.y(148) + self.s(20));
        text(hdc, note, &note_r, f.small, nc, DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
        let ct_on = boost::cleartype().unwrap_or(false);
        self.option(hdc, MONCT, &self.monct_rect(), "Текст чётче (ClearType)", ct_on, f.small);

        self.label(hdc, "ГРАФИКА ROBLOX · НЕ ТРОГАЕТ АНТИЧИТ", 176);
        let expanded = self.settings.x("gfx_all") == "1";
        self.action_btn(hdc, GFXALL, &self.gfxall_rect(), if expanded { "▴ Свернуть (18)" } else { "▾ Все галочки (18)" }, false);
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
        let st = &self.settings;
        let checks: [(u32, &str, bool); 18] = [
            (RGRASS, "Без травы", r.no_grass),
            (RSKY, "Серое небо", r.gray_sky),
            (RLOD, "Простые модели (FPS)", r.low_detail),
            (RLIGHT, "Заморозить свет (FPS)", r.pause_light),
            (RDPI, "Без масштаба Windows", r.no_dpi),
            (RMOTION, "Меньше тряски камеры", st.xon("motion")),
            (RFS, "Полный экран Alt+Enter", r.exclusive_fs),
            (RFSO, "Без FSO-оптимизации", st.xon("fso")),
            (RFULL, "Сразу во весь экран", st.xon("rfull")),
            (RWINOPT, "Оптимизация окон", st.xon("winopt")),
            (RANIM, "Без анимаций и прозрачности окон", st.xon("anim")),
            (RMOUSE, "Мышь без ускорения", st.xon("mouse")),
            (RSTATS, "Счётчик FPS и пинга", st.xon("pstats")),
            (RBADGE, "Без всплывающих наград", st.xon("nobadge")),
            (RPLIST, "Скрыть таблицу игроков", st.xon("noplist")),
            (RCHAT, "Чат свёрнут при входе", st.xon("nochat")),
            (RSTICKY, "Без залипания Shift", st.xon("sticky")),
            (RWINKEY, "Без кнопки Win в игре", st.xon("nowin")),
        ];
        if expanded {
            for (i, (id, t, on)) in checks.iter().enumerate() {
                self.checkbox(hdc, *id, &self.rchk_rect(i), t, *on);
            }
        } else {
            // быстрый путь вместо сетки галочек: один честный совет про «Умный подбор»
            let card_r = self.r(CX, 330, self.cw(), 118);
            card(hdc, &card_r, CARD(), SEL(), self.s(2));
            self.glow(&card_r, 12, GLOW(), if dark() { 0.3 } else { 0.18 });
            let t1 = rect(card_r.left + self.s(14), card_r.top + self.s(8), card_r.right - self.s(14), card_r.top + self.s(26));
            text(hdc, "НЕ ХОЧЕШЬ КОПАТЬСЯ В 18 ГАЛОЧКАХ?", &t1, f.label, INK3(), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
            let t2 = rect(card_r.left + self.s(14), card_r.top + self.s(24), card_r.right - self.s(14), card_r.top + self.s(62));
            text(hdc, "«Умный подбор» сам посмотрит твой ПК, применит всё безопасное и подскажет, если FPS не вырастет (обычно упирается в сам сервер Roblox).", &t2, f.small, INK(), DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);
            self.action_btn(hdc, GFXSMART, &self.gfxsmart_rect(), "✦ Открыть «Умный подбор»", true);
            let t3 = rect(self.gfxsmart_rect().right + self.s(12), self.gfxsmart_rect().top, card_r.right - self.s(10), self.gfxsmart_rect().bottom);
            text(hdc, "или разверни все галочки справа сверху →", &t3, f.small, INK3(), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
        }
        self.action_btn(hdc, RPOTATO, &self.rbtn_rect(0), "⚡ Максимум FPS", false);
        self.option(hdc, RRESET, &self.rbtn_rect(1), "Сбросить", false, f.body);
        self.action_btn(hdc, RESTART, &self.rbtn_rect(2), &self.restart_label(), true);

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
        text(hdc, &st, &self.row(512, 32), f.small, col, DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);

        // ----- свои текстуры, звуки и оформление (отдельные страницы) -----
        self.label(hdc, "ТЕКСТУРЫ, ЗВУКИ И ОФОРМЛЕНИЕ ROBLOX · ФАЙЛЫ НА ТВОЁМ ПК, БЕЗ БАНА", 552);
        self.action_btn(hdc, TEXOPEN, &self.texopen_rect(), "Текстуры и звуки  →", false);
        self.action_btn(hdc, UIOPEN, &self.uiopen_rect(), "Оформление Roblox  →", false);
        let n = self.settings.tex.len();
        let mut ui: Vec<String> = Vec::new();
        if !self.settings.x("ui_font").is_empty() {
            ui.push(format!("шрифт {}", rbxui::font_name(self.settings.x("ui_font"))));
        }
        if !self.settings.x("ui_tint").is_empty() {
            ui.push(format!("значки {}", rbxui::tint_name(self.settings.x("ui_tint")).to_lowercase()));
        }
        let sum = if n == 0 && ui.is_empty() {
            "Пластик, небо, звуки; шрифт и цвет значков Roblox, меню. Видишь только ты.".to_string()
        } else if n == 0 {
            format!("Сейчас: {}", ui.join(" · "))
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
            let mut all = list;
            all.extend(ui);
            format!("Сейчас: {}", all.join(" · "))
        };
        let o = self.uiopen_rect();
        let sr = rect(o.right + self.s(12), o.top - self.s(3), self.cr(), o.bottom + self.s(3));
        text(hdc, &sum, &sr, f.small, INK2(), DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);
    }

    /// Страница «Оформление Roblox» (на вкладке «Графика»).
    unsafe fn draw_ui_page(&self, hdc: HDC) {
        let f = &self.fonts;
        let st = &self.settings;
        self.label(hdc, "ШРИФТ ROBLOX · МЕНЮ, ЧАТ И ТЕКСТ В ИГРАХ", 96);
        self.action_btn(hdc, RESTART, &self.uirestart_rect(), &self.restart_label(), true);
        self.action_btn(hdc, TEXBACK, &self.texback_rect(), "← Назад к графике", false);
        self.checkbox(hdc, UIAUTORS, &self.autors_rect(), "Сам перезапускать Roblox после смены (иначе он не увидит)", st.x("autors") != "0");
        let font = st.x("ui_font");
        let fcur = if font.is_empty() {
            0
        } else {
            rbxui::FONT_PRESETS.iter().position(|p| p.0 == font).map(|i| i + 1).unwrap_or(7)
        };
        for i in 0..8 {
            let (name, hf) = match i {
                0 => ("Родной".to_string(), f.small),
                7 => (if fcur == 7 { format!("Свой ✓") } else { "Свой…".to_string() }, f.small),
                _ => {
                    let h = self.ui_fonts.get(i - 1).copied().unwrap_or(null_mut());
                    (rbxui::FONT_PRESETS[i - 1].1.to_string(), if h.is_null() { f.small } else { h })
                }
            };
            self.option(hdc, UIFONT0 + i as u32, &self.uifont_rect(i), &name, fcur == i, hf);
        }
        let (m, c) = self.msg_color(&self.ui_msg, "Весь текст Roblox — этим шрифтом (кнопки сами показывают, как он выглядит). «Свой…» — любой TTF/OTF.");
        text(hdc, &m, &self.row(172, 34), f.small, c, DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);

        self.label(hdc, "ЦВЕТ ЗНАЧКОВ · МЕНЮ ESC, ВЕРХНЯЯ ПАНЕЛЬ, КНОПКИ ROBLOX", 206);
        let tint = st.x("ui_tint");
        let tcur = if tint.is_empty() { 0 } else { rbxui::TINTS.iter().position(|t| t.0 == tint).map(|i| i + 1).unwrap_or(0) };
        for i in 0..8 {
            let r = self.uitint_rect(i);
            let name = if i == 0 { "Родной" } else { rbxui::TINTS[i - 1].1 };
            self.option(hdc, UITINT0 + i as u32, &r, name, tcur == i, f.small);
            if i > 0 {
                let c = rbxui::TINTS[i - 1].2;
                let sw = rect(r.left + self.s(6), r.bottom - self.s(7), r.right - self.s(6), r.bottom - self.s(3));
                fill(hdc, &sw, rgb((c >> 16) as u8, (c >> 8) as u8, c as u8));
            }
        }
        let (m, c) = self.msg_color(&self.tint_msg, "Белые значки интерфейса Roblox станут цветными. Цветные (Robux и т.п.) не трогаю.");
        text(hdc, &m, &self.row(264, 34), f.small, c, DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);

        self.label(hdc, "МЕНЮ ROBLOX · ТО ЖЕ, ЧТО «ESC → НАСТРОЙКИ» В САМОМ ROBLOX", 298);
        let tr = st.x("ui_transp").parse::<usize>().unwrap_or(0).min(3);
        let ts = st.x("ui_text").parse::<usize>().unwrap_or(0).min(3);
        let rows: [(&str, u32, usize, [&str; 4]); 2] = [
            ("Фон меню", UITR0, tr, ["Как в Roblox", "Прозрачный", "Плотнее", "Сплошной"]),
            ("Текст меню", UITS0, ts, ["Как в Roblox", "Обычный", "Крупный", "Самый крупный"]),
        ];
        for (row, (name, id0, cur, opts)) in rows.iter().enumerate() {
            let c0 = self.uirow_rect(row as i32, 0);
            let lr = rect(self.cl(), c0.top, c0.left - self.s(4), c0.bottom);
            text(hdc, name, &lr, f.body, INK(), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
            for (i, o) in opts.iter().enumerate() {
                self.option(hdc, id0 + i as u32, &self.uirow_rect(row as i32, i), o, *cur == i, f.small);
            }
        }
        let (m, c) = self.msg_color(&self.gbs_msg, "Пишу в настройки самого Roblox, пока он закрыт (открыт — поставлю после перезапуска).");
        text(hdc, &m, &self.row(382, 34), f.small, c, DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);

        self.label(hdc, "СВОИ ФОТО И ТЕМА", 418);
        self.action_btn(hdc, UISKY, &self.uibtn_rect(0), "Своё фото — небом", false);
        self.action_btn(hdc, UICUR, &self.uibtn_rect(1), "Своя картинка — курсором", false);
        self.action_btn(hdc, UITHEME, &self.uibtn_rect(2), "Тёмная/светлая тема ↗", false);
        let (m, c) = if !self.restart_msg.is_empty() {
            (self.restart_msg.clone(), if self.restart_msg.starts_with('✓') { GREEN } else { INK2() })
        } else {
            self.msg_color(&self.ui_msg_theme(), "")
        };
        text(hdc, &m, &self.row(480, 34), f.small, c, DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);
        self.note(
            hdc,
            "Честно: платные темы, фон и цвета самого приложения Roblox хранятся на серверах Roblox — поменять их можно только взломом клиента, а это бан. \
             Здесь всё, что можно безопасно: файлы шрифтов, значков, неба и курсора на твоём ПК (как моды Bloxstrap) и настройки, которые есть в самом Roblox. \
             Видишь только ты. «Вернуть всё как было» на вкладке «FPS» вернёт родное.",
            520,
            66,
        );
    }

    /// Подсказка под кнопками «Свои фото и тема».
    fn ui_msg_theme(&self) -> String {
        "Небо — в играх со стандартным небом (Crossroads). Курсор — на вкладке «Прицел». Тема — в настройках аккаунта Roblox.".into()
    }

    /// Страница «Текстуры и звуки» (на вкладке «Графика»).
    unsafe fn draw_tex_page(&self, hdc: HDC) {
        let f = &self.fonts;
        self.label(hdc, "ТЕКСТУРЫ ROBLOX · ЧТО МЕНЯЕМ", 96);
        self.checkbox(hdc, UIAUTORS, &self.autors_rect(), "Сам перезапускать Roblox после смены (иначе он не увидит)", self.settings.x("autors") != "0");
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
        if !imgs.is_empty() || !snds.is_empty() {
            self.action_btn(hdc, TEXTRY, &self.textry_rect(), "Проверить в Crossroads ▶", true);
        }
        for (i, id) in imgs.iter().take(5).enumerate() {
            let n = Self::tex_name(id);
            let t = if self.tex_src(id).is_some() { format!("{n} ✓") } else { n.to_string() };
            self.option(hdc, TEXMAT0 + i as u32, &self.texmat_rect(i), &t, self.tex_target == *id, f.small);
        }
        self.option(hdc, RBXREPORT, &self.texrep_rect(), "Отчёт: что в файлах", false, f.small);
        if self.tex_stale || self.auto_rs != 0 || self.restarting {
            let fr = self.texfix_rect();
            let w = if self.restarting {
                "Перезапускаю Roblox — после этого он покажет новые файлы."
            } else if self.auto_rs != 0 {
                "Roblox читает файлы только при запуске — сейчас сам перезапущу его (вернёт в ту же игру):"
            } else {
                "Roblox открыт со СТАРЫМИ файлами — он читает их только при запуске. Перезапусти:"
            };
            text(hdc, w, &rect(self.cl(), fr.top, fr.left - self.s(8), fr.bottom), f.small, RED, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            self.action_btn(hdc, RESTART, &fr, &self.restart_label(), true);
        } else if let Some(w) = self.tex_warn() {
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
                    _ => rbxtex::presets_for(self.tex_target)[i - 1].1,
                };
                let cr = rect(r.left + self.s(2), r.bottom - self.s(24), r.right - self.s(2), r.bottom - self.s(4));
                text(hdc, name, &cr, f.small, if sel { SEL_TEXT() } else { INK() }, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
                if sel {
                    self.glow(&r, 8, GLOW(), if dark() { 0.22 } else { 0.12 });
                }
            }
        }
        if !imgs.is_empty() && self.tex_colored() {
            // цвет солнца / луны: чистые цвета (бледные Roblox высвечивает почти в белый)
            let first = self.texcol_rect(0);
            text(hdc, "Цвет:", &rect(self.cl(), first.top, first.left - self.s(6), first.bottom), f.small, INK2(), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
            let cur = self.body_color();
            for i in 0..=8 {
                let r = self.texcol_rect(i);
                let id = TEXCOL0 + i as u32;
                let sel = if i == 0 { cur.is_empty() } else { rbxtex::BODY_COLORS[i - 1].0 == cur };
                let border = if sel { INK() } else if self.hover == id { INK3() } else { LINE() };
                if i == 0 {
                    card(hdc, &r, CARD(), border, self.s(2));
                    text(hdc, "узор", &r, f.small, INK2(), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                } else {
                    let v = u32::from_str_radix(rbxtex::BODY_COLORS[i - 1].0, 16).unwrap_or(0xFFFFFF);
                    card(hdc, &r, rgb((v >> 16) as u8, (v >> 8) as u8, v as u8), border, self.s(2));
                }
                if sel {
                    let o = rect(r.left - self.s(2), r.top - self.s(2), r.right + self.s(2), r.bottom + self.s(2));
                    frame(hdc, &o, INK(), 1);
                }
            }
            let last = self.texcol_rect(8);
            let (tm, tc) = self.msg_color(&self.tex_msg, "Нажми на форму — встанет в выбранном цвете. Если в игре есть дымка (Atmosphere), края солнца Roblox светит своим цветом.");
            text(hdc, &tm, &rect(last.right + self.s(12), last.top - self.s(6), self.cr(), last.bottom + self.s(18)), f.small, tc, DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);
        } else {
            let (tm, tc) = self.msg_color(&self.tex_msg, "Нажми на узор — сразу поставится. Видишь только ты. Графика в Roblox — от 3 и выше, иначе текстуры не видны.");
            text(hdc, &tm, &self.row(294, 34), f.small, tc, DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);
        }

        self.label(hdc, "ЗВУКИ ПЕРСОНАЖА · В ИГРАХ СО СТАНДАРТНЫМИ ЗВУКАМИ", 340);
        if snds.is_empty() {
            text(hdc, "В этой версии Roblox звуков персонажа на ПК нет.", &self.row(364, 24), f.small, INK2(), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
        }
        for (row, id) in snds.iter().take(SND_ROWS).enumerate() {
            text(hdc, Self::tex_name(id), &self.snd_name_rect(row), f.body, INK(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            let opts = Self::snd_opts(id);
            let n = opts.len();
            let cur = match self.tex_src(id) {
                None => 0,
                Some(s) if s == rbxtex::MUTE => 1,
                Some(s) if s == rbxtex::OOF && n == 4 => 2,
                Some(_) => n - 1,
            };
            for (opt, t) in opts.iter().enumerate() {
                self.option(hdc, SND0 + (row * 4 + opt) as u32, &self.snd_rect(row, opt, n), t, cur == opt, f.small);
            }
        }
        let (sm, sc) = self.msg_color(&self.snd_msg, "Свой звук — MP3, OGG или WAV до 8 МБ. Слышишь только ты. «Oof!» — классический звук смерти Roblox.");
        text(hdc, &sm, &self.row(494, 30), f.small, sc, DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);
        self.note(
            hdc,
            "Честно: с ПК Roblox берёт пластик, шипы, солнце, луну, стандартное небо и стандартные звуки персонажа. Небо и звуки, которые игра \
             поставила свои (MWT, Warfare Tycoon и т.п.), приходят с серверов — их не меняет никто без читов. Бана нет.",
            530,
            44,
        );
    }

    /// Почему текстуры могут быть не видны в игре (графика на минимуме).
    fn tex_warn(&self) -> Option<String> {
        let q = TEX_Q.load(Relaxed);
        if self.settings.rbx.quality == 1 {
            Some("Графика «Мин» (или «Максимум FPS») — на минимуме Roblox вообще не рисует текстуры!".into())
        } else if self.settings.rbx.quality == 0 && (1..=3).contains(&q) {
            Some(format!("В Roblox графика {q} из 10 — на такой Roblox не рисует текстуры материалов!"))
        } else if self.settings.rbx.quality == 0 && q == 0 {
            Some("Графика Roblox на «Авто» — Roblox может сам поставить минимум, и текстур не будет.".into())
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
        if self.gfx_view == 2 {
            return;
        }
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
        }
    }

    unsafe fn draw_boost(&self, hdc: HDC) {
        let f = &self.fonts;
        self.label(hdc, "ROBLOX", 96);
        let rr = self.restart_rect();
        self.action_btn(hdc, RESTART, &rr, &self.restart_label(), true);
        let msg = if !self.restart_msg.is_empty() {
            self.restart_msg.clone()
        } else if self.game.is_roblox() {
            "Закроет Roblox и сразу откроет снова — новые настройки графики применятся. \
             Если зашёл в игру с сайта — вернёт в ту же игру."
                .to_string()
        } else {
            "Откроет Roblox с новыми настройками графики.".to_string()
        };
        let mc = if self.restart_msg.starts_with('✓') { GREEN } else { INK2() };
        let ur = self.undo_rect();
        let mr = rect(rr.right + self.s(14), rr.top - self.s(2), ur.left - self.s(14), rr.bottom + self.s(4));
        text(hdc, &msg, &mr, f.small, mc, DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);
        self.action_btn(hdc, UNDO, &ur, "↺ Вернуть всё как было", false);

        self.label(hdc, "УСКОРЕНИЕ, ПОКА ИГРАЕШЬ · ВСЁ ВОЗВРАЩАЕТСЯ САМО", 158);
        let s = &self.settings;
        let cap_note = format!(
            "Как «Esc → Настройки → Частота кадров» в самом Roblox: до {} FPS вместо 60. Ставится, пока Roblox закрыт.",
            self.fps_cap_value()
        );
        let rows: [(u32, &str, bool, &str); 11] = [
            (
                BPRIO,
                "Высокий приоритет игре",
                s.boost_prio,
                "Процессор и видеокарта — игре в первую очередь, без «экономии» Windows, пока ты в игре.",
            ),
            (
                BBG,
                "Притормозить фоновые программы",
                s.boost_bg,
                "Браузеры, лаунчеры, облака — низкий приоритет; мало памяти — освобождаем её для игры. Discord не трогаем.",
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
                BTRIM,
                "Сразу освобождать память у тяжёлых программ",
                s.boost_trim,
                "Браузеры и лаунчеры держат минимум памяти — игре больше. Работает вместе с «Притормозить фоновые».",
            ),
            (
                BVFX,
                "Визуальные эффекты Windows — «наилучшая производительность»",
                self.settings.x("vfx") == "1",
                "Тени, анимации и прозрачность окон отключаются — меньше нагрузка на ПК. Полностью применится после перезахода в Windows.",
            ),
        ];
        for (i, (id, t, on, n)) in rows.iter().enumerate() {
            let r = self.bchk_rect(i);
            self.checkbox(hdc, *id, &r, t, *on);
            let nr = rect(r.left + self.s(28), r.bottom - self.s(1), r.right, r.bottom + self.s(14));
            text(hdc, n, &nr, f.small, INK2(), DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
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
        let fr = self.fps_test_rect();
        let label = if self.fps_test.is_some() { "■ Остановить замер" } else { "▶  Замерить FPS" };
        self.action_btn(hdc, FPS_TEST, &fr, label, self.fps_test.is_none() && self.game.pid != 0);
        let mr = self.memnow_rect();
        self.action_btn(hdc, MEMNOW, &mr, "🧹 Освободить память", true);
        let tr = rect(sr.left + self.s(12), sr.top + self.s(5), mr.left - self.s(10), sr.bottom - self.s(3));
        let font = if st.chars().count() > 90 { f.small } else { f.body_b };
        text(hdc, &st, &tr, font, col, DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);
        self.note(
            hdc,
            "Безопасно: в игры и их память ничего не пишем, разгона и драйверов нет — железу ничего не грозит. Всё, что \
             меняется, программа запоминает и возвращает сама (даже после сбоя), а кнопка выше возвращает всё сразу.",
            592,
            34,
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
        let live_note = match self.fps_watch.as_ref() {
            Some(w) if w.base > 0.0 => format!(
                "Слежу за FPS игры: сейчас {:.0}, обычно {:.0}{}. Просел или ПК забит — сам дам игре приоритет и притормозю фон.",
                w.fps,
                w.base,
                if self.fps_drops > 0 { format!(" · ловил просадок: {}", self.fps_drops) } else { String::new() }
            ),
            _ => "Просел FPS в игре или забиты процессор и память — сам даст игре приоритет, притормозит фон и освободит память.".to_string(),
        };
        text(hdc, &live_note, &rect(nr.left + self.s(28), nr.top, nr.right, nr.bottom), f.small, INK2(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);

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

    // ---------- вкладка «Запись» ----------
    fn rec_go_rect(&self) -> RECT {
        self.cols(2, 0, 118, 52)
    }
    fn rec_shot_rect(&self) -> RECT {
        self.cols(2, 1, 118, 52)
    }
    /// «Настройки записи…» — справа от заголовка (строго в пределах строки заголовка)
    fn rec_sets_rect(&self) -> RECT {
        self.r(CX + self.cw() - 190, 88, 190, 24)
    }
    /// «Знак: вкл/выкл» слева от «Настройки записи…» — чтобы не искать галочку в глубине страницы
    fn rec_wm_quick_rect(&self) -> RECT {
        self.r(CX + self.cw() - 190 - 6 - 150, 88, 150, 24)
    }
    // страница «Настройки записи»
    /// 0 — без курсора, 1 — звук, 2 — срезать панель, 3 — рамка и всплывашка
    fn rec_chk_rect(&self, i: usize) -> RECT {
        self.cols(2, i % 2, 116 + (i / 2) as i32 * 26, 24)
    }
    /// 0–1 — кадры в секунду, 2–4 — качество
    fn rec_opt_rect(&self, i: usize) -> RECT {
        self.cols(5, i, 278, 30)
    }
    /// 0 — клавиша записи, 1 — скриншота, 2 — «Повтора»
    fn rec_hk_rect(&self, i: usize) -> RECT {
        self.cols(3, i, 334, 30)
    }
    fn rpl_len_rect(&self, i: usize) -> RECT {
        self.cols(4, i, 398, 30)
    }
    /// куда сохранять: диски (до трёх) и «Открыть папку» (+ «Вернуть как было», если папка своя)
    fn rec_drv_n(&self) -> i32 {
        if rec::out_dir() != rec::default_out_dir() { 5 } else { 4 }
    }
    fn rec_drv_rect(&self, i: usize) -> RECT {
        self.cols(self.rec_drv_n(), i, 482, 30)
    }
    fn rec_folder_rect(&self) -> RECT {
        self.cols(self.rec_drv_n(), 3, 482, 30)
    }
    fn rec_reset_rect(&self) -> RECT {
        self.cols(5, 4, 482, 30)
    }
    // главная: «Повтор» одной строкой (кнопка «Сохранить» — только пока он идёт)
    fn rpl_chk_rect(&self) -> RECT {
        let w = if rec::replay_running() { self.cw() - 196 } else { self.cw() };
        self.r(CX, 216, w, 32)
    }
    fn rpl_save_rect(&self) -> RECT {
        self.r(CX + self.cw() - 190, 216, 190, 32)
    }
    fn rec_join_rect(&self) -> RECT {
        if self.rec_files.is_empty() {
            self.r(CX + self.cw() - 160 - 8 - 210, 258, 210, 26)
        } else {
            self.r(CX + self.cw() - 372, 258, 202, 26)
        }
    }
    fn rec_file_rect(&self, i: usize) -> RECT {
        self.row(292 + i as i32 * 54, 50)
    }
    /// «Открыть папку» внизу списка записей — где лежат ВСЕ записи (не только свежие)
    fn rec_folder_list_rect(&self) -> RECT {
        let y = 292 + self.rec_n() as i32 * 54 + 6;
        self.r(CX + self.cw() - 168, y, 168, 22)
    }
    /// строка-подсказка слева от кнопки «Открыть папку»
    fn rec_hint_rect(&self) -> RECT {
        let y = 292 + self.rec_n() as i32 * 54 + 6;
        self.r(CX, y, self.cw() - 178, 22)
    }
    /// «↗ Поделиться» на карточке записи (слева от «В папке»)
    fn rec_share_rect(&self, i: usize) -> RECT {
        let r = self.rec_file_rect(i);
        rect(r.right - self.s(8 + 44 + 8 + 128), r.top + self.s(9), r.right - self.s(8 + 44 + 8), r.bottom - self.s(9))
    }
    // страница «Поделиться»
    fn sh_prev_rect(&self) -> RECT {
        self.r(CX, 124, 296, 166)
    }
    fn sh_t_rect(&self, i: usize) -> RECT {
        let w = (self.cw() - 308 - 6) / 2;
        self.r(CX + 308 + (i % 2) as i32 * (w + 6), 124 + (i / 2) as i32 * 64, w, 56)
    }
    /// миниатюра записи (16:9) — справа от квадратика
    fn rec_thumb_rect(&self, i: usize) -> RECT {
        let r = self.rec_file_rect(i);
        let cb = self.rec_sel_rect(i);
        let h = r.bottom - r.top - self.s(8);
        let top = r.top + self.s(4);
        rect(cb.right, top, cb.right + h * 16 / 9, top + h)
    }
    /// значок «папка» справа на карточке записи
    fn rec_dir_rect(&self, i: usize) -> RECT {
        let r = self.rec_file_rect(i);
        rect(r.right - self.s(8 + 44), r.top + self.s(9), r.right - self.s(8), r.bottom - self.s(9))
    }
    fn ed_dir_rect(&self) -> RECT {
        self.r(CX + self.cw() - 150 - 8 - 160, 90, 160, 28)
    }
    /// квадратик «в склейку» слева на карточке записи
    fn rec_sel_rect(&self, i: usize) -> RECT {
        let r = self.rec_file_rect(i);
        rect(r.left, r.top, r.left + self.s(38), r.bottom)
    }
    /// сколько записей влезает в окно
    fn rec_n(&self) -> usize {
        ((self.lh + SHIFT - 30 - 292) / 54).clamp(2, REC_NMAX as i32) as usize
    }
    /// максимум прокрутки списка записей (в строках)
    fn rec_scroll_max(&self) -> usize {
        self.rec_files.len().saturating_sub(self.rec_n())
    }
    /// текущий отступ прокрутки с зажимом по границам
    fn rec_scroll_vis(&self) -> usize {
        self.rec_scroll.min(self.rec_scroll_max())
    }
    /// перечитать папку с записями; top — прокрутить к свежей в начало
    fn rec_refresh(&mut self, top: bool) {
        self.rec_files = rec::recent(REC_MAX);
        let max = self.rec_files.len().saturating_sub(self.rec_n());
        self.rec_scroll = if top { 0 } else { self.rec_scroll.min(max) };
    }
    fn rec_aimt_rect(&self) -> RECT {
        self.r(CX + self.cw() - 160, 258, 160, 26)
    }
    // ---------- вкладка «Место на диске» ----------
    fn dsk_drv_rect(&self, i: usize, n: usize) -> RECT {
        self.cols(n.clamp(1, 4) as i32, i, 114, 50)
    }
    fn dsk_cat_rect(&self, i: usize) -> RECT {
        self.cols(2, i % 2, 194 + (i / 2) as i32 * 30, 28)
    }
    fn dsk_clean_rect(&self) -> RECT {
        self.row(346, 40)
    }
    fn dsk_apps_rect(&self) -> RECT {
        self.r(CX + self.cw() - 220, 410, 220, 26)
    }
    fn dsk_row_rect(&self, i: usize) -> RECT {
        self.row(442 + i as i32 * 34, 30)
    }
    /// сколько больших папок влезает
    fn dsk_n(&self) -> usize {
        ((self.lh + SHIFT - 30 - 442) / 34).clamp(3, 8) as usize
    }
    fn dsk_open_rect(&self, i: usize) -> RECT {
        let r = self.dsk_row_rect(i);
        rect(r.right - self.s(5 + 86), r.top + self.s(3), r.right - self.s(5), r.bottom - self.s(3))
    }
    fn dsk_move_rect(&self, i: usize) -> RECT {
        let r = self.dsk_row_rect(i);
        rect(r.right - self.s(5 + 86 + 6 + 140), r.top + self.s(3), r.right - self.s(5 + 86 + 6), r.bottom - self.s(3))
    }
    /// низ области редактора (над строкой состояния), в старых координатах
    fn ed_bottom(&self) -> i32 {
        self.lh + SHIFT - 60
    }
    fn ed_back_rect(&self) -> RECT {
        self.r(CX + self.cw() - 150, 90, 150, 28)
    }
    fn ed_prev_rect(&self) -> RECT {
        let b = self.ed_bottom();
        self.row(124, (b - 150 - 124).max(160))
    }
    /// размер превью в пикселях (под него плеер делает кадры)
    fn ed_prev_px(&self) -> (i32, i32) {
        let pr = self.ed_prev_rect();
        (pr.right - pr.left - self.s(4), pr.bottom - pr.top - self.s(4))
    }
    fn ed_bar_rect(&self) -> RECT {
        self.row(self.ed_bottom() - 140, 48)
    }
    fn ed_play_rect(&self) -> RECT {
        self.r(CX, self.ed_bottom() - 82, 56, 42)
    }
    fn ed_time_rect(&self) -> RECT {
        self.r(CX + 66, self.ed_bottom() - 82, 330, 42)
    }
    fn ed_ai_rect(&self) -> RECT {
        self.r(CX + self.cw() - 210 - 8 - 170, self.ed_bottom() - 82, 170, 42)
    }
    fn ed_save_rect(&self) -> RECT {
        self.r(CX + self.cw() - 210, self.ed_bottom() - 82, 210, 42)
    }
    /// x-координаты дорожки шкалы (пиксели): начало и ширина
    fn ed_track(&self) -> (i32, i32) {
        let b = self.ed_bar_rect();
        let pad = self.s(10);
        (b.left + pad, (b.right - b.left - 2 * pad).max(1))
    }
    fn ed_x_of(&self, t: i64) -> i32 {
        let (x0, w) = self.ed_track();
        x0 + ((t as f64 / self.ed_dur.max(1) as f64) * w as f64) as i32
    }
    fn ed_t_of(&self, x: i32) -> i64 {
        let (x0, w) = self.ed_track();
        (((x - x0) as f64 / w as f64).clamp(0.0, 1.0) * self.ed_dur as f64) as i64
    }

    fn rec_opts(&self) -> rec::Opts {
        let st = &self.settings;
        rec::Opts {
            hide_cursor: st.x("rec_cur") != "0",
            crop_top: st.xon("rec_crop"),
            fps: if st.x("rec_fps") == "30" { 30 } else { 60 },
            quality: match st.x("rec_q") {
                "0" => 0,
                "2" => 2,
                _ => 1,
            },
            audio: st.x("rec_audio") != "0",
            mic: st.x("rec_mic") != "0",
            clean_edges: st.x("rec_clean") == "1",
        }
    }
    /// «Водяной знак игры» — включён по умолчанию
    fn rec_wm(&self) -> bool {
        self.settings.x("wm") != "0"
    }
    /// Обновить водяной знак в записи/«Повторе» по текущей игре (выключить — None).
    fn wm_sync(&mut self) {
        let name = self.rbx.game_name.trim().to_string();
        let want = self.rec_wm() && self.rbx.in_game && !name.is_empty();
        if !want {
            if self.wm_game.take().is_some() {
                trace("watermark: знак выключен (нет игры или игры без названия / выключен в настройках)");
                rec::set_watermark(None);
            }
            return;
        }
        let icon = self.rbx.icon.as_ref().map(|i| {
            let mut v = Vec::with_capacity(i.px.len() * 4);
            for &p in &i.px {
                v.push((p & 0xFF) as u8);
                v.push(((p >> 8) & 0xFF) as u8);
                v.push(((p >> 16) & 0xFF) as u8);
                v.push(((p >> 24) & 0xFF) as u8);
            }
            (v, i.w.max(0) as u32, i.h.max(0) as u32)
        });
        let key = format!("{name}|{}", icon.as_ref().map(|(_, w, h)| w * 100000 + *h).unwrap_or(0));
        if self.wm_game.as_deref() == Some(key.as_str()) {
            return;
        }
        self.wm_game = Some(key);
        trace(&format!("watermark: знак включён на видео — «{name}»{}", if icon.is_some() { " с иконкой" } else { " без иконки" }));
        rec::set_watermark(Some(windows_capture::watermark::WatermarkData { name, icon }));
    }
    /// красная рамка во время записи и всплывашка скриншота
    fn rec_ovl(&self) -> bool {
        self.settings.x("rec_ovl") != "0"
    }
    /// клавиша записи (0) / скриншота (1) / «Сохранить повтор» (2)
    fn rec_vk(&self, i: usize) -> u32 {
        let k = ["hk_rec", "hk_shot", "hk_rpl"][i.min(2)];
        self.settings
            .x(k)
            .parse::<u32>()
            .ok()
            .filter(|v| (7..255).contains(v))
            .unwrap_or([VK_F7 as u32, VK_F8 as u32, 0x78 /* F9 */][i.min(2)])
    }
    unsafe fn reg_hotkeys(&mut self) {
        UnregisterHotKey(self.hwnd, HK_REC);
        UnregisterHotKey(self.hwnd, HK_SHOT);
        UnregisterHotKey(self.hwnd, HK_REPLAY);
        // раздел «Запись» убран из меню — его клавиши не перехватываем
        if self.tab_hidden(TAB_REC as usize) {
            self.rec_hk_fail = false;
            self.rpl_hk_fail = false;
            return;
        }
        let a = RegisterHotKey(self.hwnd, HK_REC, MOD_NOREPEAT, self.rec_vk(0));
        let b = RegisterHotKey(self.hwnd, HK_SHOT, MOD_NOREPEAT, self.rec_vk(1));
        let c = RegisterHotKey(self.hwnd, HK_REPLAY, MOD_NOREPEAT, self.rec_vk(2));
        self.rec_hk_fail = a == 0 || b == 0;
        self.rpl_hk_fail = c == 0;
    }
    fn replay_secs(&self) -> u32 {
        self.settings.x("rpl_s").parse::<u32>().ok().filter(|v| RPL_LENS.contains(v)).unwrap_or(30)
    }
    /// «Повтор» включён — держим последние секунды окна игры (кроме времени обычной записи).
    unsafe fn replay_tick(&mut self) {
        rec::replay_poll();
        let want = self.settings.xon("rpl") && !self.tab_hidden(TAB_REC as usize) && !rec::recording() && !rec::finishing();
        let h = if want { rec::window_of(self.game.pid).or_else(rec::find_roblox).unwrap_or(0) } else { 0 };
        let cur = rec::replay_window();
        if h != 0 {
            if cur != 0 && cur != h {
                rec::replay_stop();
            } else if !rec::replay_running() && IsIconic(h as HWND) == 0 {
                let _ = rec::replay_start(h, self.rec_opts(), self.replay_secs());
            }
        } else if rec::replay_running() && cur != 0 {
            rec::replay_stop();
        }
    }
    /// «Сохранить повтор» (клавиша или кнопка)
    unsafe fn replay_save_now(&mut self) {
        match rec::replay_save() {
            Ok(()) => {
                self.rec_msg = "Сохраняю повтор…".into();
                overlay::note(rec::replay_window(), "Сохраняю повтор…", 1.5);
            }
            Err(e) => {
                overlay::note(GetForegroundWindow() as isize, &e, 2.5);
                self.rec_msg = e;
            }
        }
    }
    /// Поделиться файлом: 0 YouTube, 1 TikTok, 2 Medal, 3 Discord/Telegram, 4 копия 9:16, 5 папка.
    unsafe fn share_to(&mut self, i: usize, p: &std::path::Path) {
        if !p.exists() {
            self.sh_msg = "Файла уже нет — вернись к записям.".into();
            return;
        }
        // сам файл — в буфер обмена (Ctrl+V в чат или в окно загрузки, где это умеют)
        let copied = i != 4 && share::copy_file(self.hwnd as isize, p);
        let mb = std::fs::metadata(p).map(|m| m.len() as f64 / 1_048_576.0).unwrap_or(0.0);
        self.sh_msg = match i {
            0 => {
                open_url(share::YOUTUBE_UPLOAD);
                show_in_folder(p);
                "↗ Открыл загрузку YouTube и папку с роликом (файл выделен) — перетащи его в окно браузера или нажми там \
                 «Выбрать файлы». Вертикальный ролик до 3 минут YouTube сам сделает Shorts."
                    .into()
            }
            1 => {
                open_url(share::TIKTOK_UPLOAD);
                show_in_folder(p);
                "↗ Открыл загрузку TikTok и папку с роликом — перетащи файл в окно браузера. Для TikTok лучше копия \
                 «Вертикально 9:16»."
                    .into()
            }
            2 => match share::medal_exe() {
                Some(exe) => {
                    open_url(&exe.to_string_lossy());
                    show_in_folder(p);
                    "↗ Открыл Medal и папку с роликом — перетащи файл в окно Medal (или «Library → Import»), там \
                     «Post» — и ролик в профиле, или «Create Link» — ссылка для друзей."
                        .into()
                }
                None => {
                    open_url(share::MEDAL_DOWNLOAD);
                    "Medal не установлен — открыл страницу скачивания. Загружать ролики Medal разрешает только из своего \
                     приложения (в браузере нельзя)."
                        .into()
                }
            },
            3 => {
                if copied {
                    let big = if mb > 10.0 {
                        format!(" Ролик {mb:.0} МБ: в Discord без Nitro лимит 10 МБ — обрежь его в редакторе (нажми на запись).")
                    } else {
                        String::new()
                    };
                    format!("✓ Ролик скопирован — открой чат в Discord или Telegram и нажми Ctrl+V.{big}")
                } else {
                    "Не получилось положить файл в буфер обмена — попробуй ещё раз.".into()
                }
            }
            4 => {
                if share::vertical_busy() {
                    "Уже делаю вертикальную копию…".into()
                } else {
                    share::start_vertical(p.to_path_buf());
                    "Делаю копию 9:16 (1080×1920): игра целиком посередине, сверху и снизу — она же, размытая. \
                     В первый раз скачается FFmpeg (~30 МБ)."
                        .into()
                }
            }
            _ => {
                show_in_folder(p);
                "Открыл папку — файл выделен: перетащи его куда нужно (или он уже в буфере — Ctrl+V).".into()
            }
        };
    }

    /// Окно, которое пишем: по горячей клавише — то, где ты сейчас (если это не автокликер),
    /// с кнопки — окно запущенной игры.
    /// «Скрывать интерфейс Roblox при записи» (Shift+F6) — по умолчанию включено
    fn hide_hud(&self) -> bool {
        self.settings.x("rec_hud") != "0"
    }
    /// Прятать свой прицел на время записи и скриншота (отдельная галочка).
    fn hide_aim(&self) -> bool {
        self.settings.x("xh_hide_rec") != "0"
    }

    /// Спрятать на время захвата всё, что не должно попасть в кадр: свои оверлеи и интерфейс Roblox (Shift+F6).
    /// Игра захватывается через WGC — отдельные окна поверх неё в кадр не попадают; прячем на всякий случай и чтобы не мешали играть.
    fn hide_for_capture(&mut self, game: isize, kind: u8) {
        let already = CAPTURE_HIDE.swap(true, Relaxed);
        CAPTURE_HIDE_KIND.store(kind, Relaxed);
        unsafe {
            self.refresh_indicator();
            self.update_xhair();
            self.hud.update(self.scale);
        }
        weapons::CAPTURE_HIDE.store(true, Relaxed);
        if already && self.cap_hud != 0 {
            return; // интерфейс игры уже спрятан (снимаем кадр во время записи)
        }
        self.cap_hud = 0;
        if self.game.is_roblox() && self.hide_hud() && game != 0 {
            clicker::hotkey_mute(true); // свой F6 на время глушим, чтобы не переключить кликер
            unsafe {
                hud_toggle_game(game);
            }
            clicker::hotkey_mute(false);
            self.cap_hud = game;
        }
    }

    /// Вернуть после захвата всё обратно (если запись ещё идёт — ждём её конца).
    fn show_after_capture(&mut self) {
        if rec::recording() || rec::finishing() {
            return;
        }
        CAPTURE_HIDE.store(false, Relaxed);
        CAPTURE_HIDE_KIND.store(0, Relaxed);
        weapons::CAPTURE_HIDE.store(false, Relaxed);
        unsafe {
            self.refresh_indicator();
            self.update_xhair();
            self.hud.update(self.scale);
        }
        let game = self.cap_hud;
        self.cap_hud = 0;
        if game != 0 {
            clicker::hotkey_mute(true);
            unsafe {
                hud_toggle_game(game);
            }
            clicker::hotkey_mute(false);
        }
    }

    unsafe fn rec_target(&self, hotkey: bool) -> isize {
        if hotkey {
            let fg = GetForegroundWindow();
            if !fg.is_null() && fg != self.hwnd {
                return fg as isize;
            }
        }
        rec::window_of(self.game.pid).or_else(rec::find_roblox).unwrap_or(0)
    }

    /// «Куда сохранять записи»: другой диск — новые записи идут туда, старые переезжают вместе с ними.
    unsafe fn rec_switch_dir(&mut self, dst: PathBuf, label: &str) {
        let cur = rec::out_dir();
        if cur == dst {
            self.rec_msg = "И так туда — отменять нечего.".into();
            return;
        }
        if rec::recording() || rec::starting() || rec::finishing() || rec::replay_saving() || self.rec_joining {
            self.rec_msg = "Не сейчас: идёт запись или сохранение — останови её, потом меняй папку.".into();
            return;
        }
        if disk::move_busy() {
            self.rec_msg = "Уже переношу файлы — подожди немного.".into();
            return;
        }
        let has = std::fs::read_dir(&cur).map(|mut d| d.next().is_some()).unwrap_or(false);
        if !has {
            self.apply_rec_dir(&dst);
            self.rec_msg = format!("✓ Новые записи: {label} — {}", dst.display());
            return;
        }
        disk::start_move(format!("Записи → {label}"), cur, dst, None, true);
        self.rec_msg = format!("Переношу записи ({label})…");
    }

    unsafe fn rec_pick_drive(&mut self, l: char) {
        let cur = rec::out_dir();
        if disk::drive_of(&cur) == Some(l) {
            return;
        }
        let def = rec::default_out_dir();
        let dst = if disk::drive_of(&def) == Some(l) { def.clone() } else { PathBuf::from(format!("{l}:\\AutoClicker записи")) };
        self.rec_switch_dir(dst, &format!("диск {l}:"));
    }

    /// Отменить случайный выбор диска: вернуться в стандартную папку (старые записи переедут вместе).
    unsafe fn rec_reset_dir(&mut self) {
        let def = rec::default_out_dir();
        self.rec_switch_dir(def, "как было");
    }
    /// Запомнить папку записей (обычная — без своей настройки).
    fn apply_rec_dir(&mut self, dst: &std::path::Path) {
        if dst == rec::default_out_dir().as_path() {
            self.settings.set_x("rec_dir", "");
            rec::set_out_dir(None);
        } else {
            self.settings.set_x("rec_dir", &dst.to_string_lossy());
            rec::set_out_dir(Some(dst.to_path_buf()));
        }
        self.save();
        self.rec_refresh(false);
        self.rec_sel.clear();
    }

    unsafe fn rec_toggle(&mut self, hotkey: bool) {
        if rec::recording() {
            rec::stop();
            overlay::rec_stop();
            self.rec_msg = "Сохраняю запись…".into();
            self.invalidate();
            return;
        }
        // места нет — запись всё равно оборвётся с ошибкой; лучше сразу сказать, что делать
        let od = rec::out_dir();
        if let Some((free, _)) = disk::free_space(&od) {
            if free < 500 * 1_048_576 {
                self.rec_msg = format!(
                    "Не начал запись: на диске {}: свободно всего {} — ролик не влезет. Вкладка «Место на диске»: почисти мусор \
                     одной кнопкой, или выбери для записей другой диск в «Настройках записи».",
                    disk::drive_of(&od).unwrap_or('C'),
                    disk::size_text(free)
                );
                self.invalidate();
                return;
            }
        }
        let h = self.rec_target(hotkey);
        // на время обычной записи «Повтор» отдыхает (вторая запись того же окна — лишняя нагрузка)
        if rec::replay_running() {
            rec::replay_stop();
        }
        // прячем интерфейс игры и свои оверлеи ДО старта захвата — первый же кадр будет чистым
        self.hide_for_capture(h, 1);
        match rec::start(h, self.rec_opts()) {
            Ok(_) => {
                self.rec_win = h;
                self.rec_msg = "Запускаю запись… (готовлю видеокарту, полсекунды)".into();
                if !hotkey && h != 0 {
                    // запись с кнопки — сразу переключаемся в игру
                    SetForegroundWindow(h as HWND);
                }
            }
            Err(e) => {
                self.rec_msg = format!("Не начал запись: {e}");
                self.show_after_capture();
            }
        }
        self.invalidate();
    }

    unsafe fn rec_shot(&mut self, hotkey: bool) {
        let h = self.rec_target(hotkey);
        self.rec_win = h;
        self.hide_for_capture(h, 2);
        if let Err(e) = rec::screenshot(h, self.rec_opts()) {
            self.rec_msg = format!("Не сделал скриншот: {e}");
            self.show_after_capture();
        }
        self.invalidate();
    }

    fn on_rec_events(&mut self) {
        let k = unsafe { keys::name(self.rec_vk(0)) };
        for e in rec::take_events() {
            self.rec_msg = match e {
                rec::Event::Started(h) => {
                    overlay::rec_start(h);
                    format!("● Идёт запись. Остановить — {k} (прямо в игре) или кнопкой здесь.")
                }
                rec::Event::Saved(p, secs) => {
                    overlay::rec_stop();
                    self.show_after_capture();
                    self.rec_refresh(true);
                    self.assistant.poke_happy();
                    let base = format!(
                        "✓ Запись сохранена ({}:{:02}): {}. Нажми на неё ниже — посмотреть и обрезать.",
                        secs / 60,
                        secs % 60,
                        p.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default()
                    );
                    // если видеокарта не успевала — честно скажем и чем помочь
                    let (skipped, dropped, frames) = rec::rec_last_stats();
                    if frames > 0 && (skipped * 100 >= frames * 2 || dropped >= 10) {
                        format!(
                            "{base} Видеокарта не успевала: пропущено {skipped} кадров — если в игре было подтормаживание, поставь 30 к/с и «Обычное» качество в «Настройки записи»."
                        )
                    } else {
                        base
                    }
                }
                rec::Event::Shot(p, img) => {
                    self.show_after_capture();
                    self.assistant.poke_happy();
                    if self.rec_ovl() {
                        overlay::toast(&img, self.rec_win);
                    }
                    format!(
                        "✓ Скриншот сохранён: {} (папка «Видео\\\\AutoClicker»)",
                        p.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default()
                    )
                }
                rec::Event::Failed(m) => {
                    if !rec::recording() {
                        overlay::rec_stop();
                    }
                    self.show_after_capture();
                    format!("Не вышло: {m}")
                }
                rec::Event::Replay(p, secs) => {
                    self.rec_refresh(true);
                    self.assistant.poke_happy();
                    overlay::note(rec::replay_window(), &format!("✓ Повтор сохранён — последние {secs} с"), 2.5);
                    format!(
                        "✓ Повтор сохранён (последние {secs} с): {}. «↗ Поделиться» — в YouTube, TikTok, Medal, Discord.",
                        p.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default()
                    )
                }
            };
        }
    }

    fn open_editor(&mut self, p: std::path::PathBuf) {
        self.rec_view = 1;
        self.ed_dur = 0;
        self.ed_pos = 0;
        self.ed_a = 0;
        self.ed_b = 0;
        self.ed_cut = false;
        self.ed_img = None;
        self.ed_busy = true;
        self.ed_msg = "Открываю видео…".into();
        self.ed_path = Some(p.clone());
        let (w, h) = self.ed_prev_px();
        player::send(player::Cmd::Size(w, h));
        player::send(player::Cmd::Open(p.clone()));
        clipedit::send(clipedit::Cmd::Open(p));
    }

    fn on_edit_replies(&mut self) {
        for r in clipedit::take() {
            match r {
                clipedit::Reply::Opened(d, _, _) => {
                    self.ed_dur = d.max(1);
                    self.ed_b = self.ed_dur;
                    self.ed_busy = false;
                    if !self.ed_msg.starts_with("Не ") {
                        self.ed_msg.clear();
                    }
                }
                // кадр-картинка нужен, только пока плеер не показывает своё
                clipedit::Reply::Thumb(_, img) => {
                    if !player::frames() {
                        self.ed_img = Some(img)
                    }
                }
                clipedit::Reply::Saved(p) => {
                    let name = p.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
                    if self.rec_joining {
                        self.rec_joining = false;
                        self.rec_sel.clear();
                        self.rec_msg = format!("✓ Склеено: {name}. Он первый в списке ниже.");
                    } else {
                        self.ed_busy = false;
                        self.ed_msg = format!("✓ Сохранено рядом с оригиналом: {name}");
                    }
                    self.rec_refresh(false);
                }
                clipedit::Reply::Failed(m) => {
                    if self.rec_joining {
                        self.rec_joining = false;
                        self.rec_msg = format!("Не вышло склеить: {m}");
                    } else {
                        self.ed_busy = false;
                        self.ed_msg = format!("Не вышло: {m}");
                    }
                }
            }
        }
        self.invalidate();
    }

    /// Новости от плеера: кадр, позиция, ошибка.
    fn on_player(&mut self) {
        let frame = player::take_frame();
        if self.tab != TAB_REC || self.rec_view != 1 {
            return;
        }
        let playing = player::playing();
        if playing && !self.ed_drag {
            self.ed_pos = player::pos().clamp(0, self.ed_dur.max(0));
            // дошли до правой ручки — стоп (смотрим ровно то, что попадёт в ролик)
            if self.ed_b < self.ed_dur && self.ed_pos >= self.ed_b {
                player::send(player::Cmd::Pause);
            }
        }
        let err = player::take_error();
        if let Some(e) = &err {
            self.ed_msg = format!("Не вышло включить плеер ({e}). Кадры видно и так, «▶» откроет плеер Windows.");
        }
        if let Some(img) = frame {
            self.ed_img = Some(img);
            // при просмотре кадры идут 30–60 раз в секунду: рисуем только видео,
            // а шкалу и время обновляем ~6 раз в секунду
            if playing && err.is_none() && self.ed_full.elapsed().as_millis() < 160 {
                unsafe { self.blit_preview() };
                return;
            }
        }
        self.ed_full = std::time::Instant::now();
        self.invalidate();
    }

    fn ed_seek_to(&mut self, t: i64) {
        if self.ed_dur <= 0 {
            return;
        }
        self.ed_pos = t.clamp(0, self.ed_dur);
        player::send(player::Cmd::Seek(self.ed_pos));
        if !player::frames() {
            // пока плеер не показал ни кадра — подстрахуемся картинкой из редактора
            clipedit::send(clipedit::Cmd::Thumb(self.ed_pos));
        }
        self.invalidate();
    }

    /// Под мышью ручка обрезки? 1 — левая, 2 — правая, 0 — нет (перемотка).
    fn ed_handle_at(&self, x: i32) -> u8 {
        let (xa, xb) = (self.ed_x_of(self.ed_a), self.ed_x_of(self.ed_b));
        let near = self.s(14);
        let (da, db) = ((x - xa).abs(), (x - xb).abs());
        if da <= near && (da < db || (da == db && x < xa)) {
            1
        } else if db <= near {
            2
        } else {
            0
        }
    }

    fn ed_drag_to(&mut self, x: i32) {
        if self.ed_dur <= 0 {
            return;
        }
        let t = self.ed_t_of(x);
        let gap = clipedit::TICKS / 2;
        match self.ed_grab {
            1 => {
                self.ed_a = t.min(self.ed_b - gap).max(0);
                let a = self.ed_a;
                self.ed_seek_to(a);
            }
            2 => {
                self.ed_b = t.max(self.ed_a + gap).min(self.ed_dur);
                let b = self.ed_b;
                self.ed_seek_to(b);
            }
            _ => self.ed_seek_to(t),
        }
        if !self.ed_msg.starts_with('✓') {
            self.ed_msg.clear();
        }
    }

    /// «✨ ИИ-монтаж»: запомнить записи и открыть чат — там пользователь опишет идею.
    unsafe fn arm_montage(&mut self, files: Vec<std::path::PathBuf>) {
        if files.is_empty() {
            self.rec_msg = "Сначала запиши игру — монтировать пока нечего.".into();
            self.invalidate();
            return;
        }
        if montage::busy() {
            self.tab = TAB_AI;
            self.ai_view = 0;
            self.place_edit();
            self.invalidate();
            return;
        }
        let names: Vec<String> = files
            .iter()
            .map(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default())
            .collect();
        self.mt_files = files;
        self.tab = TAB_AI;
        self.ai_view = 0;
        self.ai_scroll = 0;
        ai::push(
            ai::Role::Note,
            format!(
                "🎬 ИИ-монтаж. Видео: {}.\nНапиши ниже идею своими словами — что показать, какое настроение, какие надписи, \
                 какой длины. Например: «нарезка моих убийств, динамично, заголовок KILLS, подписи на каждом килле, до 30 \
                 секунд». Писать можно на любом языке — подписи будут на нём же. Я просмотрю всё видео (несколько кадров \
                 в секунду), ИИ внимательно посмотрит самые важные кадры и найдёт твои убийства, — и соберу ролик: заставка, \
                 вспышки, наезды камеры на убийствах, повтор лучшего момента. Моменты, где убивают тебя, не беру (если не \
                 попросишь «смерти»); подписи и надпись в конце — только если попросишь. Что я делаю и какие кадры смотрю — \
                 видно вверху чата.",
                names.join(", ")
            ),
        );
        self.place_edit();
        SetFocus(self.ai_edit);
        self.invalidate();
    }

    /// Во время просмотра: новый кадр рисуем прямо в окно (только видео), без перерисовки всего окна.
    unsafe fn blit_preview(&self) {
        let Some(img) = &self.ed_img else { return };
        let pr = self.ed_prev_rect();
        let (bw, bh) = (pr.right - pr.left - self.s(4), pr.bottom - pr.top - self.s(4));
        if img.w <= 0 || img.h <= 0 || img.w > bw || img.h > bh {
            self.invalidate();
            return;
        }
        let px: Vec<u32> = img
            .px
            .iter()
            .map(|p| (p & 0xFF) << 16 | (p & 0xFF00) | ((p >> 16) & 0xFF))
            .collect();
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = img.w;
        bi.bmiHeader.biHeight = -img.h;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        bi.bmiHeader.biCompression = BI_RGB;
        let dc = GetDC(self.hwnd);
        SetDIBitsToDevice(
            dc,
            (pr.left + pr.right - img.w) / 2,
            (pr.top + pr.bottom - img.h) / 2,
            img.w as u32,
            img.h as u32,
            0,
            0,
            0,
            img.h as u32,
            px.as_ptr() as *const core::ffi::c_void,
            &bi,
            DIB_RGB_COLORS,
        );
        ReleaseDC(self.hwnd, dc);
    }

    /// Плавное появление окна, потом экран загрузки уступает место содержимому.
    unsafe fn fade_tick(&mut self) {
        let ms = self.boot.elapsed().as_secs_f32() * 1000.0;
        let layered = (GetWindowLongW(self.hwnd, GWL_EXSTYLE) as u32 & WS_EX_LAYERED) != 0;
        if ms < 260.0 {
            let t = ms / 260.0;
            let a = (1.0 - (1.0 - t).powi(3)) * 255.0;
            SetLayeredWindowAttributes(self.hwnd, 0, a as u8, LWA_ALPHA);
        } else if layered {
            SetLayeredWindowAttributes(self.hwnd, 0, 255, LWA_ALPHA);
            let ex = GetWindowLongW(self.hwnd, GWL_EXSTYLE) as u32 & !WS_EX_LAYERED;
            SetWindowLongW(self.hwnd, GWL_EXSTYLE, ex as i32);
            RedrawWindow(self.hwnd, null_mut(), null_mut(), RDW_INVALIDATE | RDW_FRAME | RDW_ALLCHILDREN);
        }
        if ms > SPLASH_MS + FADE_MS + 40.0 {
            KillTimer(self.hwnd, TIMER_FADE);
            self.splash = Vec::new();
        }
        self.invalidate();
    }

    /// Экран загрузки: название, тонкая полоска загрузки, версия.
    unsafe fn draw_splash(&self, hdc: HDC, cw: i32, ch: i32, ms: f32) {
        let f = &self.fonts;
        let cy = ch / 2 - self.s(6);
        // название чуть поднимается при появлении
        let t = (ms / 320.0).clamp(0.0, 1.0);
        let dy = ((1.0 - (1.0 - t).powi(3)) * -(self.s(8) as f32)) as i32 + self.s(8);
        text(hdc, "Автокликер", &rect(0, cy - self.s(46) + dy, cw, cy + dy), f.title, INK(), DT_CENTER | DT_BOTTOM | DT_SINGLELINE);
        text(
            hdc,
            "клики · графика Roblox · запись игры",
            &rect(0, cy + self.s(6), cw, cy + self.s(28)),
            f.sub,
            INK2(),
            DT_CENTER | DT_TOP | DT_SINGLELINE,
        );
        let bw = self.s(220);
        let bx = (cw - bw) / 2;
        let by = cy + self.s(48);
        let bh = self.s(3).max(2);
        fill(hdc, &rect(bx, by, bx + bw, by + bh), LINE());
        let p = 1.0 - (1.0 - (ms / SPLASH_MS).clamp(0.0, 1.0)).powi(2);
        fill(hdc, &rect(bx, by, bx + (bw as f32 * p) as i32, by + bh), RED);
        text(
            hdc,
            &format!("версия {VERSION}"),
            &rect(0, ch - self.s(34), cw, ch - self.s(10)),
            f.small,
            INK3(),
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
    }

    unsafe fn draw_rec(&self, hdc: HDC) {
        if self.rec_view == 1 {
            self.draw_editor(hdc);
            return;
        }
        if self.rec_view == 2 {
            self.draw_share(hdc);
            return;
        }
        if self.rec_view == 3 {
            self.draw_rec_settings(hdc);
            return;
        }
        let f = &self.fonts;
        let (k1, k2) = (keys::name(self.rec_vk(0)), keys::name(self.rec_vk(1)));
        self.label(hdc, "ЗАПИСЬ ИГРЫ И СКРИНШОТЫ", 96);
        self.option(hdc, REC_SETS, &self.rec_sets_rect(), "Настройки записи…", false, f.small);
        let wm_on = self.rec_wm();
        {
            let wr = self.rec_wm_quick_rect();
            let hov = self.hover == REC_WM_Q;
            let prs = self.pressed == REC_WM_Q;
            let bg = if prs { if dark() { rgb(24, 29, 39) } else { rgb(232, 238, 247) } } else if hov { CARD_HOVER() } else { CARD() };
            card(hdc, &wr, bg, if wm_on { GREEN } else { LINE() }, 0);
            if prs {
                self.prs_frame(hdc, &wr);
            }
            text(hdc, if wm_on { "Знак: вкл" } else { "Знак: выкл" }, &wr, f.small, if wm_on { GREEN } else { INK2() }, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        }
        let go = if rec::starting() {
            "Запускаю запись…".to_string()
        } else if rec::recording() {
            let t = rec::elapsed().unwrap_or(0);
            format!("■ Остановить · {}:{:02}   ({k1})", t / 60, t % 60)
        } else if rec::finishing() {
            "Сохраняю…".to_string()
        } else {
            format!("● Начать запись   ({k1})")
        };
        self.action_btn(hdc, REC_GO, &self.rec_go_rect(), &go, true);
        self.action_btn(hdc, REC_SHOT, &self.rec_shot_rect(), &format!("Скриншот   ({k2})"), false);
        // места на диске мало — говорим сразу, до записи
        let od = rec::out_dir();
        let low = disk::free_space(&od).filter(|f| f.0 < 3 * 1_073_741_824);
        let def = if let Some((free, _)) = low {
            format!(
                "На диске {}: осталось {} — места мало, запись может оборваться. Почисти диск во вкладке «Место на диске» \
                 или выбери другой диск в «Настройках записи».",
                disk::drive_of(&od).unwrap_or('C'),
                disk::size_text(free)
            )
        } else if self.rec_hk_fail {
            format!("{k1} / {k2} заняты другой программой — смени клавиши в «Настройках записи» или жми кнопки.")
        } else {
            format!("{k1} и {k2} работают прямо в игре. Готовые ролики — ниже: нажми, чтобы посмотреть и обрезать.")
        };
        let (m, mc) = self.msg_color(&self.rec_msg, &def);
        let mc = if m.starts_with('●') || (self.rec_msg.is_empty() && low.is_some()) { RED } else { mc };
        text(hdc, &m, &self.row(176, 36), f.small, mc, DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);

        // «Повтор» — последние N секунд игры всегда под рукой (как «Клип» в Medal)
        let rpl_on = self.settings.xon("rpl");
        let secs = self.replay_secs();
        let k3 = keys::name(self.rec_vk(2));
        let len = if secs >= 60 { format!("{} мин", secs / 60) } else { format!("{secs} с") };
        let running = rec::replay_running();
        let lbl = if !rpl_on {
            format!("Повтор: всегда держать последние {len} игры — {k3} сохранит их, даже если запись не включал")
        } else if self.rpl_hk_fail {
            format!("Повтор включён, но {k3} занята другой программой — смени клавишу в «Настройках записи»")
        } else if running {
            let h = rec::replay_have().round() as u32;
            format!("Повтор идёт: держу {}:{:02} из {}:{:02} · {k3} в игре — сохранить", h / 60, h % 60, secs / 60, secs % 60)
        } else {
            format!("Повтор включён ({len}) — начнётся сам, когда запустишь Roblox")
        };
        self.checkbox(hdc, REC_RPL_ON, &self.rpl_chk_rect(), &lbl, rpl_on);
        if running {
            if rec::replay_saving() {
                let lbl = match rec::replay_save_progress() {
                    Some(p) => match p.frac {
                        Some(f) => format!("Сохраняю повтор… {}%", (f * 100.0).round() as u32),
                        None => format!("Сохраняю повтор… {} с", p.secs),
                    },
                    None => "Сохраняю повтор…".into(),
                };
                self.option(hdc, REC_RPL_SAVE, &self.rpl_save_rect(), &lbl, true, f.small);
            } else {
                self.action_btn(hdc, REC_RPL_SAVE, &self.rpl_save_rect(), &format!("Сохранить ({k3})"), true);
            }
        }

        self.label(hdc, "ТВОИ ЗАПИСИ", 264);
        let n = self.rec_sel.len();
        if self.rec_joining {
            self.option(hdc, REC_JOIN, &self.rec_join_rect(), "Склеиваю…", true, f.small);
        } else if n >= 2 {
            self.action_btn(hdc, REC_JOIN, &self.rec_join_rect(), &format!("Склеить отмеченные ({n})"), true);
        }
        let mt = if montage::busy() {
            "✨ Монтирую…".to_string()
        } else if n >= 1 {
            format!("✨ ИИ-монтаж ({n})")
        } else {
            "✨ ИИ-монтаж".to_string()
        };
        self.option(hdc, REC_AIMT, &self.rec_aimt_rect(), &mt, montage::busy(), f.small);
        if self.rec_files.is_empty() {
            text(
                hdc,
                &format!("Пока пусто. Нажми {k1} в игре, потом ещё раз {k1} — ролик появится здесь.\nУ каждой записи потом: «↗ Поделиться» — YouTube, TikTok, Medal, Discord/Telegram, копия 9:16."),
                &self.row(292, 36),
                f.small,
                INK3(),
                DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS,
            );
        }
        let vis = self.rec_n();
        let sc = self.rec_scroll_vis();
        for (i, p) in self.rec_files.iter().skip(sc).take(vis).enumerate() {
            let r = self.rec_file_rect(i);
            let id = REC_FILE0 + i as u32;
            card(hdc, &r, if self.hover == id { CARD_HOVER() } else { CARD() }, LINE(), self.s(2));
            // квадратик «в склейку» с номером по порядку
            let order = self.rec_sel.iter().position(|q| q == p);
            let cb = self.rec_sel_rect(i);
            let (mx, my) = ((cb.left + cb.right) / 2, (cb.top + cb.bottom) / 2);
            let q = self.s(9);
            let bx = rect(mx - q, my - q, mx + q, my + q);
            let hov = self.hover == REC_SEL0 + i as u32;
            let bprs = self.pressed == REC_SEL0 + i as u32;
            card(hdc, &bx, if order.is_some() || bprs { SEL() } else if hov { CARD_HOVER() } else { CARD() }, INK3(), 0);
            if bprs && order.is_none() {
                self.prs_frame(hdc, &bx);
            }
            if let Some(k) = order {
                text(hdc, &(k + 1).to_string(), &bx, f.small, SEL_TEXT(), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            }
            // миниатюра: пока грузится — тёмная рамка
            let th = self.rec_thumb_rect(i);
            fill(hdc, &th, rgb(24, 21, 18));
            let info = thumbs::get(p);
            let shr = self.rec_share_rect(i);
            let tr = rect(th.right + self.s(10), r.top + self.s(3), shr.left - self.s(10), r.top + (r.bottom - r.top) * 11 / 20);
            text(hdc, &rec::file_label(p), &tr, f.body, INK(), DT_LEFT | DT_BOTTOM | DT_SINGLELINE | DT_END_ELLIPSIS);
            let sub = match &info {
                Some(i) => {
                    let mut v: Vec<String> = Vec::new();
                    if i.secs > 0.0 {
                        let t = i.secs.round() as u64;
                        v.push(format!("{}:{:02}", t / 60, t % 60));
                    }
                    if i.w > 0 {
                        v.push(format!("{}×{}", i.w, i.h));
                    }
                    if i.bytes > 0 {
                        v.push(format!("{:.1} МБ", i.bytes as f64 / 1_048_576.0));
                    }
                    v.push("нажми — смотреть и обрезать".into());
                    v.join(" · ")
                }
                None => "загружаю превью…".to_string(),
            };
            let sr = rect(tr.left, tr.bottom + self.s(1), tr.right, r.bottom - self.s(2));
            text(hdc, &sub, &sr, f.small, INK3(), DT_LEFT | DT_TOP | DT_SINGLELINE | DT_END_ELLIPSIS);
            let dr = self.rec_dir_rect(i);
            // «↗ Поделиться»: YouTube, TikTok, Medal, Discord
            let shh = self.hover == REC_SHARE0 + i as u32;
            let shprs = self.pressed == REC_SHARE0 + i as u32;
            card(hdc, &shr, if shh || shprs { SEL() } else { CARD_HOVER() }, if shh { SEL() } else { LINE() }, 0);
            if shprs {
                self.prs_frame(hdc, &shr);
            }
            text(hdc, "↗ Поделиться", &shr, f.body_b, if shh { SEL_TEXT() } else { INK() }, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            // «папка»: где лежит этот файл
            let dh = self.hover == REC_DIR0 + i as u32;
            let dprs = self.pressed == REC_DIR0 + i as u32;
            card(hdc, &dr, if dh || dprs { SEL() } else { CARD_HOVER() }, if dh { SEL() } else { LINE() }, 0);
            if dprs {
                self.prs_frame(hdc, &dr);
            }
            let tc = if dh { SEL_TEXT() } else { INK() };
            folder_icon(hdc, &dr, tc, self.scale);
        }
        // подсказка про прокрутку и «Открыть папку» — где лежат ВСЕ записи, а не только свежие
        let below = self.rec_files.len().saturating_sub(sc + vis);
        let above = sc;
        let hint = if above > 0 || below > 0 {
            let mut h = String::new();
            if above > 0 {
                h.push_str(&format!("▲ выше — {above} {} · ", plural(above as u64, "запись", "записи", "записей")));
            }
            if below > 0 {
                h.push_str(&format!("▼ ниже ещё {below} · "));
            }
            h.push_str("колесо мыши — листать список");
            h
        } else {
            "Все записи лежат в одной папке".to_string()
        };
        text(hdc, &hint, &self.rec_hint_rect(), f.small, INK3(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        let fr = self.rec_folder_list_rect();
        self.option(hdc, REC_FOLDER, &fr, "Открыть папку", false, f.small);
    }

    /// «Настройки записи»: всё, что меняют редко, — отдельно от главной страницы.
    unsafe fn draw_rec_settings(&self, hdc: HDC) {
        let f = &self.fonts;
        let o = self.rec_opts();
        self.label(hdc, "НАСТРОЙКИ ЗАПИСИ", 96);
        self.option(hdc, REC_SET_BACK, &self.ed_back_rect(), "← К записям", false, f.small);
        let chk = [
            (REC_CUR, "Без курсора мыши", o.hide_cursor),
            (REC_AUDIO, "Звук игры (что слышно в наушниках)", o.audio),
            (REC_MIC, "Голос с микрофона (ты + игра)", o.mic),
            (REC_CROP, "Срезать верхнюю панель Roblox", o.crop_top),
            (REC_OVL, "Красная рамка и всплывающий скриншот", self.rec_ovl()),
            (REC_WM, "Водяной знак игры в записи", self.rec_wm()),
            (REC_HUD, "Скрывать интерфейс Roblox при записи (Shift+F6)", self.hide_hud()),
            (REC_XHIDE, "Прятать свой прицел при записи и скриншоте", self.hide_aim()),
            (REC_CLEAN, "Чистый кадр: урезать края с HUD игры", o.clean_edges),
        ];
        for (i, (id, t, on)) in chk.iter().enumerate() {
            self.checkbox(hdc, *id, &self.rec_chk_rect(i), t, *on);
        }
        let opts = ["30 кадров", "60 кадров", "Обычное", "Высокое", "Максимум"];
        for (i, t) in opts.iter().enumerate() {
            let sel = match i {
                0 => o.fps == 30,
                1 => o.fps == 60,
                _ => o.quality as usize == i - 2,
            };
            let id = if i < 2 { REC_FPS0 + i as u32 } else { REC_Q0 + (i - 2) as u32 };
            self.option(hdc, id, &self.rec_opt_rect(i), t, sel, f.small);
        }
        self.label2(hdc, "«ЧИСТЫЙ КАДР» УРЕЗАЕТ КРАЯ С HUD — ЦЕНТР ИГРЫ ОСТАЁТСЯ", 96, 252, 660);
        self.label(hdc, "КЛАВИШИ — РАБОТАЮТ ПРЯМО В ИГРЕ", 312);
        for i in 0..3usize {
            let wait = self.capturing && self.cap_target == (i + 1) as u8;
            let t = if wait {
                "Нажми клавишу… (Esc)".to_string()
            } else {
                format!("{}: {}", ["Запись", "Скриншот", "Повтор"][i], keys::name(self.rec_vk(i)))
            };
            let id = if i < 2 { REC_HK0 + i as u32 } else { REC_RPL_HK };
            self.option(hdc, id, &self.rec_hk_rect(i), &t, wait, f.small);
        }
        self.label(hdc, "ПОВТОР — СКОЛЬКО ПОСЛЕДНИХ СЕКУНД ДЕРЖАТЬ", 376);
        let secs = self.replay_secs();
        for (i, t) in ["15 секунд", "30 секунд", "1 минута", "2 минуты"].iter().enumerate() {
            self.option(hdc, REC_RPL_LEN0 + i as u32, &self.rpl_len_rect(i), t, secs == RPL_LENS[i], f.small);
        }
        self.label(hdc, "КУДА СОХРАНЯТЬ ЗАПИСИ", 440);
        let od = rec::out_dir();
        let cur = disk::drive_of(&od);
        let free = disk::free_space(&od).map(|f| format!(" · свободно {}", disk::size_text(f.0))).unwrap_or_default();
        text(
            hdc,
            &format!("Сейчас: {}{free}", od.display()),
            &self.row(458, 18),
            f.small,
            INK2(),
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_PATH_ELLIPSIS,
        );
        let custom = rec::out_dir() != rec::default_out_dir();
        for (i, d) in disk::drives().iter().take(3).enumerate() {
            let t = format!("Диск {}: · {} свободно", d.letter, disk::size_text(d.free));
            self.option(hdc, REC_DRV0 + i as u32, &self.rec_drv_rect(i), &t, cur == Some(d.letter), f.small);
        }
        self.option(hdc, REC_FOLDER, &self.rec_folder_rect(), "Открыть папку", false, f.small);
        if custom {
            self.option(hdc, REC_RESET, &self.rec_reset_rect(), "« Вернуть как было", false, f.small);
        }
        let (mv, pct) = disk::move_progress();
        let hint = if disk::move_busy() {
            format!("Переношу «{mv}»… {pct}%")
        } else if !self.rec_msg.is_empty()
            && (self.rec_msg.starts_with('✓') || self.rec_msg.starts_with("Не ") || self.rec_msg.contains("еренош") || self.rec_msg.contains("диск"))
        {
            self.rec_msg.clone()
        } else {
            "Мало места на диске C:? Выбери другой диск — новые записи пойдут туда, а старые переедут вместе с ними. \
             Почистить диск от мусора — вкладка «Место на диске»."
                .to_string()
        };
        let hc = if hint.starts_with('✓') { GREEN } else if hint.starts_with("Не ") { RED } else { INK3() };
        text(hdc, &hint, &self.row(522, 54), f.small, hc, DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);
    }

    /// Вкладка «Место на диске»: диски, очистка мусора одной кнопкой, что занимает место и перенос на D:.
    unsafe fn draw_disk(&self, hdc: HDC) {
        let f = &self.fonts;
        let sys = disk::system_letter();
        let gb = 1_073_741_824u64;
        self.label(hdc, "ДИСКИ КОМПЬЮТЕРА", 96);
        let ds = disk::drives();
        let n = ds.len().min(4);
        for (i, d) in ds.iter().take(4).enumerate() {
            let r = self.dsk_drv_rect(i, n);
            let id = DSK_DRV0 + i as u32;
            card(hdc, &r, if self.hover == id { CARD_HOVER() } else { CARD() }, LINE(), self.s(2));
            let low = d.free < d.total / 10 || d.free < 5 * gb;
            let pad = self.s(10);
            let mut name = if d.label.is_empty() { format!("Диск {}:", d.letter) } else { format!("{}: {}", d.letter, d.label) };
            if d.letter == sys && !d.label.to_lowercase().contains("windows") {
                name += " · Windows";
            }
            let t1 = rect(r.left + pad, r.top + self.s(4), r.right - pad, r.top + self.s(23));
            text(hdc, &name, &t1, f.body_b, INK(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            let t2 = rect(r.left + pad, r.top + self.s(22), r.right - pad, r.top + self.s(38));
            let st = format!("свободно {} из {}", disk::size_text(d.free), disk::size_text(d.total));
            text(hdc, &st, &t2, f.small, if low { RED } else { INK2() }, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            // полоска: сколько занято
            let bar = rect(r.left + pad, r.bottom - self.s(10), r.right - pad, r.bottom - self.s(5));
            fill(hdc, &bar, LINE());
            let used = d.total.saturating_sub(d.free) as f64 / d.total.max(1) as f64;
            let w = ((bar.right - bar.left) as f64 * used.clamp(0.0, 1.0)) as i32;
            fill(hdc, &rect(bar.left, bar.top, bar.left + w, bar.bottom), if low { RED } else { SEL() });
        }

        // если на системном диске мало места — Windows вытесняет кэш в файл подкачки и всё виснет
        let sys_low = ds.iter().find(|d| d.letter == sys).map(|d| d.free < d.total / 10 || d.free < 8 * gb).unwrap_or(false);
        if sys_low {
            let wr = self.row(176, 16);
            text(
                hdc,
                "⚠ Диск Windows почти полон — из-за этого всё виснет. Жми «Освободить место» ниже.",
                &wr,
                f.small,
                RED,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            );
        } else {
            self.label(hdc, "ОЧИСТКА — ТОЛЬКО МУСОР, ТВОИ ФАЙЛЫ НЕ ТРОГАЮ", 176);
        }
        let sz = disk::cat_sizes();
        let scanning = disk::scan_busy();
        let mut sum = 0u64;
        for i in 0..disk::CAT_NAMES.len() {
            let st = match sz[i] {
                Some(b) => disk::size_text(b),
                None if scanning => "считаю…".to_string(),
                None => "—".to_string(),
            };
            if self.dsk_sel[i] {
                sum += sz[i].unwrap_or(0);
            }
            let t = format!("{} — {st}", disk::CAT_NAMES[i]);
            self.checkbox(hdc, DSK_CAT0 + i as u32, &self.dsk_cat_rect(i), &t, self.dsk_sel[i]);
        }
        if disk::clean_busy() {
            self.option(hdc, DSK_CLEAN, &self.dsk_clean_rect(), "Чищу… (Windows может спросить разрешение)", true, f.body);
        } else {
            let bt = if scanning && sum == 0 {
                "Считаю, сколько можно освободить…".to_string()
            } else {
                format!("Освободить место: {}", disk::size_text(sum))
            };
            self.action_btn(hdc, DSK_CLEAN, &self.dsk_clean_rect(), &bt, true);
        }
        let other = disk::other_drive(sys);
        let (mv, pct) = disk::move_progress();
        let (m, mc) = if disk::move_busy() {
            (format!("Переношу «{mv}»… {pct}% (можно пользоваться компьютером)"), INK2())
        } else if !self.dsk_msg.is_empty() {
            self.msg_color(&self.dsk_msg, "")
        } else if scanning {
            (format!("Считаю: {}…", disk::scan_now()), INK3())
        } else if other.is_none() {
            ("Кэш программы создадут заново. Другого диска нет — переносить некуда, только чистить.".to_string(), INK3())
        } else {
            ("Кэш программы создадут заново. Для обновлений и гибернации Windows спросит разрешение.".to_string(), INK3())
        };
        text(hdc, &m, &self.row(390, 18), f.small, mc, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);

        self.label(hdc, &format!("ЧТО ЗАНИМАЕТ МЕСТО НА {sys}:"), 416);
        self.option(hdc, DSK_APPS, &self.dsk_apps_rect(), "Удалить программы и игры…", false, f.small);
        let big = disk::big();
        if big.is_empty() {
            let t = if scanning { "Считаю размеры папок…" } else { "" };
            text(hdc, t, &self.row(442, 30), f.small, INK3(), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
        }
        let maxb = big.first().map(|b| b.size).unwrap_or(1).max(1);
        for (i, b) in big.iter().take(self.dsk_n()).enumerate() {
            let r = self.dsk_row_rect(i);
            card(hdc, &r, CARD(), LINE(), self.s(2));
            let op = self.dsk_open_rect(i);
            let mr = self.dsk_move_rect(i);
            let nr = rect(r.left + self.s(10), r.top, r.left + self.s(262), r.bottom);
            text(hdc, &b.name, &nr, f.body, INK(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            let sr = rect(nr.right, r.top, nr.right + self.s(70), r.bottom);
            text(hdc, &disk::size_text(b.size), &sr, f.body_b, INK(), DT_RIGHT | DT_VCENTER | DT_SINGLELINE);
            let (x0, x1) = (sr.right + self.s(12), mr.left - self.s(12));
            if x1 > x0 {
                let cy = (r.top + r.bottom) / 2;
                let bar = rect(x0, cy - self.s(3), x1, cy + self.s(3));
                fill(hdc, &bar, LINE());
                let w = ((x1 - x0) as f64 * (b.size as f64 / maxb as f64)) as i32;
                fill(hdc, &rect(x0, bar.top, x0 + w.max(1), bar.bottom), if b.kf.is_some() { SEL() } else { INK3() });
            }
            self.option(hdc, DSK_OPEN0 + i as u32, &op, "Открыть", false, f.small);
            if let (Some(_), Some(d)) = (b.kf, other.as_ref()) {
                let sure = self.dsk_confirm.as_ref() == Some(&b.path);
                let t = if sure { "Точно? Ещё раз".to_string() } else { format!("Перенести на {}:", d.letter) };
                self.option(hdc, DSK_MOVE0 + i as u32, &mr, &t, sure, f.small);
            }
        }
    }

    /// Страница «Поделиться»: превью и куда отправить.
    unsafe fn draw_share(&self, hdc: HDC) {
        let f = &self.fonts;
        let Some(p) = self.sh_path.as_ref() else { return };
        let name = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        self.label(hdc, &format!("ПОДЕЛИТЬСЯ · {name}"), 96);
        self.option(hdc, SH_BACK, &self.ed_back_rect(), "← К записям", false, f.small);
        let pr = self.sh_prev_rect();
        fill(hdc, &pr, rgb(24, 21, 18));
        let info = thumbs::get(p);
        let mut v: Vec<String> = Vec::new();
        if let Some(i) = &info {
            if i.secs > 0.0 {
                let t = i.secs.round() as u64;
                v.push(format!("{}:{:02}", t / 60, t % 60));
            }
            if i.w > 0 {
                v.push(format!("{}×{}", i.w, i.h));
                if i.h > i.w {
                    v.push("вертикальное".into());
                }
            }
            if i.bytes > 0 {
                v.push(format!("{:.1} МБ", i.bytes as f64 / 1_048_576.0));
            }
        }
        let ir = rect(pr.left, pr.bottom + self.s(6), pr.right, pr.bottom + self.s(26));
        text(hdc, &v.join(" · "), &ir, f.small, INK2(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        let vsub = if share::vertical_busy() {
            format!("делаю… {}%", share::vertical_progress())
        } else {
            "копия для TikTok и Shorts".to_string()
        };
        let targets: [(&str, String, u32); 6] = [
            ("YouTube", "Shorts или обычное видео".into(), rgb(230, 33, 23)),
            ("TikTok", "лучше вертикально 9:16".into(), rgb(37, 200, 210)),
            ("Medal", "через приложение Medal".into(), rgb(240, 170, 0)),
            ("Discord / Telegram", "файл в буфер → Ctrl+V".into(), rgb(88, 101, 242)),
            ("Вертикально 9:16", vsub, INK2()),
            ("Показать в папке", "перетащить куда угодно".into(), INK3()),
        ];
        for (i, (t, sub, c)) in targets.iter().enumerate() {
            let r = self.sh_t_rect(i);
            let id = SH_T0 + i as u32;
            let hov = self.hover == id;
            let busy = i == 4 && share::vertical_busy();
            card(hdc, &r, if hov || busy { CARD_HOVER() } else { CARD() }, if hov { INK3() } else { LINE() }, self.s(3));
            fill(hdc, &rect(r.left, r.top, r.left + self.s(5), r.bottom), *c);
            let pad = self.s(16);
            let t1 = rect(r.left + pad, r.top + self.s(6), r.right - self.s(8), r.top + self.s(30));
            text(hdc, t, &t1, f.body_b, INK(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            let t2 = rect(r.left + pad, r.top + self.s(29), r.right - self.s(8), r.bottom - self.s(5));
            text(hdc, sub, &t2, f.small, INK2(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            if busy {
                let pw = (r.right - r.left - pad - self.s(8)) * share::vertical_progress().min(100) as i32 / 100;
                fill(hdc, &rect(r.left + pad, r.bottom - self.s(5), r.left + pad + pw, r.bottom - self.s(3)), GREEN);
            }
        }
        let (m, mc) = self.msg_color(&self.sh_msg, "Выбери, куда отправить. Программа не входит в твои аккаунты и не просит паролей.");
        text(hdc, &m, &self.row(352, 44), f.small, mc, DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);
        let how = "Как это работает: YouTube и TikTok — откроется страница загрузки и папка с выделенным файлом, \
                   перетащи его в браузер. Medal — откроется приложение Medal, перетащи файл в его окно (чтобы все записи \
                   попадали в Medal сами, укажи в Medal папку «Видео\\AutoClicker» как папку другой программы записи). \
                   Discord и Telegram — ролик уже скопирован, просто Ctrl+V в чат.";
        text(hdc, how, &self.row(404, 110), f.small, INK3(), DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);
    }

    /// Страница «Настройки»: какие разделы показывать в меню, тема.
    unsafe fn draw_settings(&self, hdc: HDC) {
        let f = &self.fonts;
        self.label(hdc, "НАСТРОЙКИ · РАЗДЕЛЫ В МЕНЮ", 96);
        text(
            hdc,
            "Убери то, чем не пользуешься, — меню слева станет короче. «Кликер» остаётся всегда. Можно и попросить ИИ: \
             «убери прицел и FPS».",
            &self.row(114, 36),
            f.small,
            INK2(),
            DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS,
        );
        let mut slot = 0usize;
        for i in 0..TAB_KEYS.len() {
            let t = i + 1;
            if t == TAB_WPN as usize {
                // раздел «Оружие» скрыт насовсем — в списке тоже не показываем (код вкладки оставлен)
                continue;
            }
            let (name, cap) = TAB_NAMES[t];
            self.checkbox(hdc, SET_TAB0 + i as u32, &self.set_tab_rect(slot), &format!("{name} — {cap}"), !self.tab_hidden(t));
            slot += 1;
        }
        let hidden = (1..TAB_NAMES.len()).filter(|&t| t != TAB_WPN as usize && self.tab_hidden(t)).count();
        self.option(hdc, SET_ALL, &self.set_all_rect(), "Показать все разделы", hidden == 0, f.small);
        self.action_btn(hdc, SET_BACK, &self.set_back_rect(), "Готово", true);
        self.label(hdc, "ОФОРМЛЕНИЕ", 418);
        self.option(hdc, SET_THEME0, &self.set_theme_rect(0), "Светлая тема", !self.settings.dark, f.small);
        self.option(hdc, SET_THEME0 + 1, &self.set_theme_rect(1), "Тёмная тема", self.settings.dark, f.small);
        text(
            hdc,
            "Что будет со скрытым разделом: зум на ПКМ и свой прицел выключаются, у «Записи» не работают её клавиши и \
             «Повтор». Настройки графики, FPS и остального остаются как были — раздел просто не мешает в меню.",
            &self.row(480, 60),
            f.small,
            INK3(),
            DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS,
        );
        self.label(hdc, "ОБНОВЛЕНИЕ", 548);
        let cur = update::current();
        if let Some(info) = update::available() {
            let btn = self.upd_btn_rect();
            let lbl = if update::downloading() {
                let (done, total) = update::progress();
                if total > 0 { format!("Скачиваю… {} %", done.saturating_mul(100) / total.max(1)) } else { "Скачиваю…".to_string() }
            } else if self.ticks < self.upd_armed {
                "Точно? Нажми ещё раз".to_string()
            } else {
                format!("Обновить до {}", info.version)
            };
            self.action_btn(hdc, SET_UPDATE, &btn, &lbl, true);
            let vr = self.row(618, 22);
            if let Some(m) = update::msg() {
                text(hdc, &m, &vr, f.small, rgb(200, 60, 40), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            } else {
                text(hdc, &format!("Сейчас стоит {cur} — нажми, поставлю сам и перезапущусь."), &vr, f.small, INK2(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            }
        } else {
            let vr = self.row(574, 26);
            let t = match update::msg() {
                Some(m) => m,
                None => format!("Автокликер {cur} — свежая версия. Проверка идёт в фоне."),
            };
            text(hdc, &t, &vr, f.small, INK3(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        }
    }

    unsafe fn draw_editor(&self, hdc: HDC) {
        let f = &self.fonts;
        let name = self
            .ed_path
            .as_ref()
            .and_then(|p| p.file_stem())
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.label(hdc, &format!("РЕДАКТОР · {name}"), 96);
        self.option(hdc, ED_BACK, &self.ed_back_rect(), "← К записям", false, f.small);
        {
            let dr = self.ed_dir_rect();
            self.option(hdc, ED_DIR, &dr, "", false, f.small);
            let dh = self.hover == ED_DIR;
            let tc = if dh { SEL_TEXT() } else { INK() };
            let ic = rect(dr.left + self.s(12), dr.top, dr.left + self.s(32), dr.bottom);
            folder_icon(hdc, &ic, tc, self.scale);
            text(hdc, "Показать в папке", &rect(ic.right + self.s(6), dr.top, dr.right - self.s(4), dr.bottom), f.small, tc, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
        }
        let pr = self.ed_prev_rect();
        fill(hdc, &pr, rgb(16, 14, 12));
        if self.ed_img.is_none() {
            let t = if self.ed_busy { "Открываю…" } else { "Нет кадра" };
            text(hdc, t, &pr, f.body, rgb(200, 190, 170), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        }
        if self.ed_dur <= 0 {
            let (m, mc) = self.msg_color(&self.ed_msg, " ");
            text(hdc, &m, &self.row(self.ed_bottom() - 140, 60), f.small, mc, DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);
            return;
        }
        // ---- шкала: зелёное между ручками — то, что останется; красная черта — где ты сейчас ----
        let b = self.ed_bar_rect();
        let (x0, w) = self.ed_track();
        let (xa, xb) = (self.ed_x_of(self.ed_a), self.ed_x_of(self.ed_b));
        let (ty0, ty1) = (b.top + self.s(12), b.bottom - self.s(12));
        card(hdc, &rect(x0, ty0, x0 + w, ty1), LINE(), LINE(), self.s(3));
        fill(hdc, &rect(xa, ty0, xb, ty1), GREEN);
        let hw = self.s(12);
        for (x, id) in [(xa, 1u8), (xb, 2u8)] {
            let hot = self.ed_drag && self.ed_grab == id;
            let hr = rect(x - hw / 2, b.top + self.s(2), x + hw - hw / 2, b.bottom - self.s(2));
            let c = if hot { RED } else { INK() };
            card(hdc, &hr, c, c, self.s(3));
            let gx = (hr.left + hr.right) / 2;
            let gc = if dark() { rgb(22, 27, 38) } else { rgb(248, 250, 255) };
            for k in [-1, 1] {
                let lx = gx + k * self.s(2);
                fill(hdc, &rect(lx - 1, hr.top + self.s(13), lx + 1, hr.bottom - self.s(13)), gc);
            }
        }
        let xp = self.ed_x_of(self.ed_pos);
        let k = self.s(2).max(2);
        fill(hdc, &rect(xp - k / 2, b.top - self.s(3), xp + k - k / 2, b.bottom + self.s(3)), RED);
        card(hdc, &rect(xp - self.s(5), b.top - self.s(9), xp + self.s(5), b.top - self.s(1)), RED, RED, self.s(5));

        // ---- управление: ▶ / пауза, время, ИИ-монтаж, сохранить ----
        let pb = self.ed_play_rect();
        self.action_btn(hdc, ED_PLAY, &pb, " ", false);
        let ic = SEL_TEXT();
        let (cx, cy) = ((pb.left + pb.right) / 2, (pb.top + pb.bottom) / 2);
        if player::playing() {
            let (bw, bh) = (self.s(5), self.s(16));
            fill(hdc, &rect(cx - self.s(7), cy - bh / 2, cx - self.s(7) + bw, cy + bh / 2), ic);
            fill(hdc, &rect(cx + self.s(2), cy - bh / 2, cx + self.s(2) + bw, cy + bh / 2), ic);
        } else {
            text(hdc, "▶", &rect(pb.left + self.s(3), pb.top, pb.right, pb.bottom), f.big, ic, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        }
        let tr = self.ed_time_rect();
        let mid = (tr.top + tr.bottom) / 2;
        text(
            hdc,
            &format!("{} / {}", clipedit::fmt_time(self.ed_pos), clipedit::fmt_time(self.ed_dur)),
            &rect(tr.left, tr.top, tr.right, mid + self.s(2)),
            f.body_b,
            INK(),
            DT_LEFT | DT_BOTTOM | DT_SINGLELINE,
        );
        let cut = self.ed_a > 0 || self.ed_b < self.ed_dur;
        let sel = if cut {
            format!(
                "останется {} – {} ({})",
                clipedit::fmt_time(self.ed_a),
                clipedit::fmt_time(self.ed_b),
                clipedit::fmt_time((self.ed_b - self.ed_a).max(0))
            )
        } else {
            "ещё не обрезано".to_string()
        };
        text(hdc, &sel, &rect(tr.left, mid + self.s(3), tr.right, tr.bottom), f.small, if cut { GREEN } else { INK3() }, DT_LEFT | DT_TOP | DT_SINGLELINE);
        let mt = if montage::busy() { "✨ Монтирую…" } else { "✨ ИИ-монтаж" };
        self.option(hdc, ED_AIMT, &self.ed_ai_rect(), mt, montage::busy(), f.body_b);
        let sv = if self.ed_busy { "Сохраняю…" } else { "Сохранить обрезку" };
        self.action_btn(hdc, ED_SAVE, &self.ed_save_rect(), sv, true);
        let (m, mc) = self.msg_color(
            &self.ed_msg,
            "Тяни белые ручки по краям полосы — что между ними (зелёное), то и останется. Щёлкни по полосе — перемотка, \
             по видео — пауза. «✨ ИИ-монтаж» — ИИ сам найдёт лучшие моменты и смонтирует. Оригинал не трогаю.",
        );
        text(hdc, &m, &self.row(self.ed_bottom() - 34, 36), f.small, mc, DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);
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
        let cr = self.ai_chat_rect();
        card(hdc, &cr, CARD(), INK3(), self.s(2));
        // панель ИИ-монтажа: что программа и ИИ делают прямо сейчас
        let live = if self.side_hidden() {
            None // в чистом полноэкранном режиме монтаж живёт в правом превью (draw_live_preview)
        } else {
            montage::LIVE.lock().ok().and_then(|g| g.clone())
        };
        let ct = match &live {
            Some(lv) => self.draw_live(hdc, lv),
            None => cr.top,
        };

        let mut msgs: Vec<ai::Msg> = ai::CHAT.lock().map(|c| c.clone()).unwrap_or_default();
        if busy {
            let secs = ai::busy_secs();
            let t = if secs >= 2 { format!("ИИ думает… ({secs} с)") } else { "ИИ думает…".to_string() };
            msgs.push(ai::Msg { role: ai::Role::Note, text: t });
        }
        match voice::STATE.load(Relaxed) {
            1 => msgs.push(ai::Msg { role: ai::Role::Note, text: "Слушаю… говори, я сам остановлюсь, когда замолчишь (или нажми микрофон ещё раз)".into() }),
            2 => msgs.push(ai::Msg { role: ai::Role::Note, text: "Распознаю речь…".into() }),
            _ => {}
        }
        // таймлайн шагов ИИ виден только пока он думает и только в чистом полноэкранном режиме:
        // ходы после последнего вопроса — шаги (поиск, чтение страниц, GitHub, рисование), с живым «пульсом» текущего
        let timeline = busy && self.side_hidden();
        let last_user = msgs.iter().rposition(|m| m.role == ai::Role::User);
        let step_from = last_user.map(|u| u + 1).unwrap_or(usize::MAX);
        let chips = self.ai_chips();
        let pad = self.s(12);
        let inner = cr.right - cr.left - pad * 2;
        let bw = inner * 4 / 5;
        let ip = self.s(10); // поля внутри «пузыря»
        let gap = self.s(8);
        // высоты сообщений меряем только когда чат или ширина поменялись (иначе каждая перерисовка
        // заново меряет весь чат — окно тормозит, особенно во время монтажа)
        let key = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            inner.hash(&mut h);
            self.scale.to_bits().hash(&mut h);
            for m in &msgs {
                (m.role == ai::Role::Note, m.role == ai::Role::User).hash(&mut h);
                m.text.hash(&mut h);
            }
            for m in &msgs {
                for u in preview::image_urls(&m.text) {
                    preview::slot_state(&u).hash(&mut h);
                }
            }
            // свёрнутость кодовых блоков влияет на высоты — включаем в ключ
            self.ai_code_stamp.get().hash(&mut h);
            h.finish()
        };
        let cached = {
            let c = self.ai_layout.borrow();
            if c.0 == key && c.1.len() == msgs.len() { Some((c.1.clone(), c.2)) } else { None }
        };
        let (blocks, total) = match cached {
            Some(v) => v,
            None => {
                let mut blocks: Vec<(i32, i32)> = Vec::with_capacity(msgs.len()); // (ширина, высота)
                let mut total = 0;
                // картинки-ссылки в ответе: место под изображение (или плитку «Загружаю…»)
                let img_extra = |m: &ai::Msg| -> i32 {
                    let mut add = 0;
                    for url in preview::image_urls(&m.text) {
                        match preview::slot_state(&url) {
                            1 => {
                                if let Some(im) = preview::get(&url) {
                                    let iw = bw - ip * 2 - self.s(2);
                                    let ih = ((iw as f32) * im.h.max(1) as f32 / im.w.max(1) as f32).round() as i32;
                                    add += self.s(2) + ih.min(self.s(240)) + self.s(4);
                                }
                            }
                            2 => {}
                            _ => add += self.s(2) + self.s(74) + self.s(4),
                        }
                    }
                    add
                };
                for (i, m) in msgs.iter().enumerate() {
                    let step = timeline && i >= step_from;
                    if m.role == ai::Role::Ai && m.text.contains("```") {
                        // пузырь с кодом: плитки во всю ширину — считаем по тем же правилам, что и рисуем
                        let tile_w = bw - ip * 2 - self.s(4);
                        let mut h = 0;
                        let mkey = msg_hash(&m.text);
                        let mut run_i = 0usize;
                        for (is_code, body, _lang) in Self::chat_runs(&m.text) {
                            if is_code {
                                let open = self.ai_code_open.borrow().contains(&(mkey, run_i));
                                run_i += 1;
                                h += self.code_tile_h(hdc, &body, open) + self.s(6);
                            } else {
                                h += self.text_h(hdc, body.trim_end(), f.body, bw - ip * 2 - self.s(4)) + self.s(6);
                            }
                        }
                        h = (h - self.s(6)).max(self.s(10));
                        let h = h + img_extra(m);
                        blocks.push((bw, h + ip * 2 - self.s(2)));
                        total += blocks.last().unwrap().1 + gap;
                        continue;
                    }
                    let font = if m.role == ai::Role::Note { f.small } else { f.body };
                    let maxw = if m.role == ai::Role::Note { if step { inner - self.s(17) } else { inner } } else { bw - ip * 2 };
                    let one = text_width(hdc, &m.text, font);
                    let w = if m.text.contains('\n') { maxw } else { one.min(maxw) + self.s(2) };
                    let h = self.text_h(hdc, &m.text, font, w);
                    let (mut bwid, mut bh) = if m.role == ai::Role::Note { (w, h + self.s(4)) } else { (w + ip * 2, h + ip * 2 - self.s(2)) };
                    if m.role == ai::Role::Ai {
                        let extra = img_extra(m);
                        if extra > 0 {
                            bwid = bw;
                            bh += extra;
                        }
                    }
                    blocks.push((bwid, bh));
                    total += bh + gap;
                }
                *self.ai_layout.borrow_mut() = (key, blocks.clone(), total);
                (blocks, total)
            }
        };
        // пустой чат: подсказки внизу — сообщения над ними
        let cb = if chips { self.ai_q_rect(0).top - self.s(4) } else { cr.bottom };
        let area = cb - ct - pad * 2;
        let maxs = (total - area).max(0);
        self.ai_max.set(maxs);
        let scroll = self.ai_scroll.min(maxs);
        SaveDC(hdc);
        IntersectClipRect(hdc, cr.left + 2, ct + 2, cr.right - 2, cr.bottom - 2);
        let mut y = cb - pad + scroll;
        let mut rail_prev: Option<i32> = None;
        self.code_hits.borrow_mut().clear();
        let mut code_cid = 0u32;
        for (i, (m, (w, h))) in msgs.iter().zip(blocks.iter()).enumerate().rev() {
            let step = timeline && i >= step_from;
            y -= h;
            if y + h < ct {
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
                        let imgs = preview::image_urls(&m.text);
                        let mut yy = r.top + ip - self.s(1);
                        if m.text.contains("```") {
                            let tile_w = bw - ip * 2 - self.s(4);
                            let mkey = msg_hash(&m.text);
                            let mut run_i = 0usize;
                            for (is_code, body, lang) in Self::chat_runs(&m.text) {
                                if is_code {
                                    let run = run_i;
                                    run_i += 1;
                                    let open = self.ai_code_open.borrow().contains(&(mkey, run));
                                    let th = self.code_tile_h(hdc, &body, open);
                                    let tile = rect(r.left + ip, yy, r.left + ip + tile_w, yy + th);
                                    let hov_t = self.hover == AI_CODETGL0 + code_cid;
                                    card(hdc, &tile, code_bg(), if hov_t { ai_accent() } else { code_line() }, 0);
                                    fill(hdc, &rect(tile.left, tile.top + self.s(9), tile.left + self.s(3), tile.bottom - self.s(9)), if self.side_hidden() { ai_accent() } else { SEL_HOVER() });
                                    // шапка файла: «светофор», имя, строки, копирование
                                    let cy = tile.top + self.s(18);
                                    for (k, c) in [rgb(209, 102, 84), rgb(226, 180, 70), rgb(99, 189, 106)].iter().enumerate() {
                                        disc(hdc, tile.left + self.s(15) + k as i32 * self.s(12), cy, self.s(3), *c, *c);
                                    }
                                    let fname = Self::code_file_name(&lang, &body);
                                    let lname = if lang.trim().is_empty() { String::new() } else { format!("   ·   {}", lang.trim().to_uppercase()) };
                                    let name_r = rect(tile.left + self.s(52), tile.top + self.s(2), (tile.right - self.s(170)).max(tile.left + self.s(80)), tile.top + self.s(35));
                                    text(hdc, &format!("{fname}{lname}"), &name_r, f.small, ai_accent_soft(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
                                    let copy_w = self.s(98);
                                    let copy_chip = rect(tile.right - self.s(8) - copy_w, tile.top + self.s(5), tile.right - self.s(8), tile.top + self.s(31));
                                    let hov_c = self.hover == AI_CODECOPY0 + code_cid;
                                    card(hdc, &copy_chip, if hov_c { CARD_HOVER() } else { code_bg() }, if hov_c { ai_accent() } else { code_line() }, 0);
                                    text(hdc, "Копировать", &copy_chip, f.small, if hov_c { ai_accent() } else { INK2() }, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                                    let lines_n = body.lines().count();
                                    let chev = if open { "▴" } else { "▾" };
                                    let info_r = rect(copy_chip.left - self.s(102), tile.top, copy_chip.left - self.s(12), tile.top + self.s(36));
                                    text(hdc, &format!("{lines_n} строк {chev}"), &info_r, f.small, INK3(), DT_RIGHT | DT_VCENTER | DT_SINGLELINE);
                                    {
                                        let mut ch = self.code_hits.borrow_mut();
                                        if (ch.len() as u32) < (AI_CODECOPY0 - AI_CODETGL0) * 2 {
                                            ch.push(CodeHit { id: AI_CODECOPY0 + code_cid, mkey, run, rect: copy_chip, body: body.clone() });
                                            ch.push(CodeHit { id: AI_CODETGL0 + code_cid, mkey, run, rect: rect(tile.left, tile.top, copy_chip.left, tile.top + self.s(36)), body: String::new() });
                                        }
                                    }
                                    code_cid += 1;
                                    if open {
                                        let sep_y = tile.top + self.s(36);
                                        fill(hdc, &rect(tile.left, sep_y, tile.right, sep_y + 1), code_line());
                                        let area = rect(tile.left, sep_y + 1, tile.right, tile.bottom - self.s(2));
                                        self.paint_code(hdc, &body, &lang, area);
                                    }
                                    yy += th + self.s(6);
                                } else {
                                    let th = self.text_h(hdc, body.trim_end(), f.body, bw - ip * 2 - self.s(4));
                                    let tr = rect(r.left + ip, yy, r.right - ip, yy + th + self.s(2));
                                    text(hdc, body.trim_end(), &tr, f.body, INK(), DT_LEFT | DT_WORDBREAK | DT_NOPREFIX);
                                    yy += th + self.s(6);
                                }
                            }
                        } else {
                            let tr = rect(r.left + ip, yy, r.right - ip + self.s(2), r.bottom);
                            text(hdc, &m.text, &tr, f.body, INK(), DT_LEFT | DT_WORDBREAK | DT_NOPREFIX);
                            yy += self.text_h(hdc, &m.text, f.body, bw - ip * 2 - self.s(4)) + self.s(6);
                        }
                        // картинки-превью (если есть)
                        for url in &imgs {
                            let iw = bw - ip * 2 - self.s(2);
                            match preview::slot_state(url) {
                                1 => {
                                    if let Some(im) = preview::get(url) {
                                        let ih = ((iw as f32) * im.h.max(1) as f32 / im.w.max(1) as f32).round() as i32;
                                        let ih = ih.min(self.s(240));
                                        let ir = rect(r.left + ip + self.s(1), yy + self.s(2), r.left + ip + self.s(1) + iw, yy + self.s(2) + ih);
                                        card(hdc, &ir, code_bg(), code_line(), 0);
                                        self.chat_imgs.borrow_mut().push((url.clone(), ir.left + self.s(2), ir.top + self.s(2), ir.right - ir.left - self.s(4), ir.bottom - ir.top - self.s(4)));
                                        yy += self.s(2) + ih + self.s(4);
                                    }
                                }
                                2 => {}
                                _ => {
                                    let ir = rect(r.left + ip + self.s(1), yy + self.s(2), r.left + ip + self.s(1) + iw, yy + self.s(2) + self.s(74));
                                    card(hdc, &ir, CARD_OFF(), LINE(), 0);
                                    // живая строка состояния: сколько уже скачалось и как быстро
                                    let line = match preview::progress(url) {
                                        Some((got, total, sec)) => {
                                            let mb = |b: u64| b as f32 / 1_048_576.0;
                                            if total > 0 {
                                                let pct = got as f32 / total as f32 * 100.0;
                                                format!("Загружаю… {:.0}% ({:.1} из {:.1} МБ · {} с)", pct, mb(got), mb(total), sec)
                                            } else if got > 0 {
                                                format!("Загружаю… получено {:.1} МБ ({} с)", mb(got), sec)
                                            } else {
                                                format!("Загружаю картинку… ({} с)", sec)
                                            }
                                        }
                                        None => "Скачиваю картинку…".to_string(),
                                    };
                                    text(hdc, &line, &rect(ir.left, ir.top, ir.right, ir.bottom - self.s(14)), f.small, INK3(), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                                    // тонкая полоса хода: проценты, если сервер сказал размер
                                    let bw2 = ir.right - ir.left - self.s(24);
                                    let bx = ir.left + self.s(12);
                                    let by = ir.bottom - self.s(16);
                                    fill(hdc, &rect(bx, by, bx + bw2, by + self.s(4)), LINE());
                                    let frac = preview::progress_fraction(url).unwrap_or_else(|| {
                                        let t = (self.ticks % 40) as f32 / 40.0;
                                        (t * std::f32::consts::PI).sin().abs() * 0.35 + 0.05
                                    });
                                    fill(hdc, &rect(bx, by, bx + (bw2 as f32 * frac) as i32, by + self.s(4)), ai_accent());
                                    yy += self.s(2) + self.s(74) + self.s(4);
                                }
                            }
                        }
                    }
                    ai::Role::Note => {
                        if step {
                            // шаг таймлайна: точка на «рельсе» + текст с отступом; текущий шаг пульсирует
                            let dot_x = cr.left + pad + self.s(5);
                            let cy = y + h / 2;
                            if let Some(py) = rail_prev {
                                fill(hdc, &rect(dot_x - self.s(1), cy, dot_x + self.s(2), py), ai_accent_soft());
                            }
                            let is_active = busy && i + 1 == msgs.len();
                            if is_active {
                                let ph = ((self.ticks % 24) as f32 / 24.0 * std::f32::consts::TAU).sin();
                                let rr = self.s(5) + (ph * self.s(2) as f32) as i32;
                                disc(hdc, dot_x, cy, rr.max(self.s(4)) + self.s(2), ai_accent_soft(), ai_accent_soft());
                                disc(hdc, dot_x, cy, self.s(3), ai_accent(), ai_accent());
                            } else {
                                disc(hdc, dot_x, cy, self.s(4), ai_accent(), ai_accent());
                            }
                            rail_prev = Some(cy);
                            let c = if is_active {
                                ai_accent()
                            } else if m.text.starts_with('✓') {
                                GREEN
                            } else if m.text.starts_with('⚠') || m.text.starts_with('⚡') {
                                if dark() { AMBER } else { RED }
                            } else {
                                INK2()
                            };
                            let r = rect(cr.left + pad + self.s(17), y + self.s(2), cr.right - pad, y + h);
                            text(hdc, &m.text, &r, f.small, c, DT_LEFT | DT_WORDBREAK | DT_NOPREFIX);
                        } else {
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
            }
            y -= gap;
        }
        RestoreDC(hdc, -1);
        if scroll < maxs {
            let r = rect(cr.right - self.s(170), ct + self.s(4), cr.right - self.s(8), ct + self.s(20));
            text(hdc, "▲ колесо мыши — выше", &r, f.small, INK3(), DT_RIGHT | DT_VCENTER | DT_SINGLELINE);
        }

        if chips {
            for (k, (t, _)) in AI_QUESTIONS.iter().enumerate() {
                self.option(hdc, AI_Q0 + k as u32, &self.ai_q_rect(k), t, false, f.small);
            }
        }

        // строка ввода: поле, микрофон, отправить — без лишних слов
        let ir = self.ai_input_rect();
        let focus = GetFocus() == self.ai_edit;
        card(hdc, &ir, CARD(), if focus { SEL() } else { INK3() }, self.s(2));
        let mr = self.ai_mic_rect();
        let vs = voice::STATE.load(Relaxed);
        let mic_on = vs == 1;
        let mprs = self.pressed == AI_MIC;
        let mbg = if mic_on { RED } else if mprs { if dark() { rgb(24, 29, 39) } else { rgb(232, 238, 247) } } else if self.hover == AI_MIC { CARD_HOVER() } else { CARD() };
        card(hdc, &mr, mbg, if mic_on { RED } else { INK3() }, if mprs { 0 } else { self.s(2) });
        if mprs {
            self.prs_frame(hdc, &mr);
        }
        if mic_on {
            // «волна» громкости голоса под значком
            let lv = voice::LEVEL.load(Relaxed).min(100) as i32;
            let bw = (mr.right - mr.left - self.s(16)) * lv.max(8) / 100;
            let cx = (mr.left + mr.right) / 2;
            fill(hdc, &rect(cx - bw / 2, mr.bottom - self.s(7), cx + bw / 2, mr.bottom - self.s(5)), rgb(248, 250, 255));
            self.glow(&mr, 10, RED, if dark() { 0.35 } else { 0.2 });
        }
        let mic_glyph = if vs == 2 { "\u{E895}" } else if mic_on { "\u{E71A}" } else { "\u{E720}" };
        text(hdc, mic_glyph, &mr, f.icon, if mic_on { rgb(248, 250, 255) } else { INK() }, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        let sr2 = self.ai_send_rect();
        let sprs = self.pressed == AI_SEND;
        let sbg = if busy { SEL() } else if sprs || self.hover == AI_SEND { RED_HOVER } else { RED };
        card(hdc, &sr2, sbg, sbg, if sprs { 0 } else { self.s(2) });
        if sprs {
            self.prs_frame(hdc, &sr2);
        }
        text(hdc, if busy { "\u{E895}" } else { "\u{E724}" }, &sr2, f.icon, if busy { SEL_TEXT() } else { rgb(248, 250, 255) }, DT_CENTER | DT_VCENTER | DT_SINGLELINE);

        // нижняя строка: галочка, «Очистить», модель
        let pi = self.settings.ai_provider.min(ai::PROVIDERS.len() - 1);
        let has_key = pi == 0 || !self.settings.ai_keys[pi].trim().is_empty();
        let model = if self.settings.ai_model.is_empty() { "авто".to_string() } else { ai::model_label(&self.settings.ai_model) };
        let st = if pi == 0 {
            format!("⚙ Модель: {model}")
        } else if has_key {
            format!("⚙ {} · {model}", ai::PROVIDERS[pi].name)
        } else {
            format!("⚠ {}: вставь ключ", ai::PROVIDERS[pi].name)
        };
        let (copy, full_r, clear_r, settings_r, narrow, auto_r) = self.ai_bottom_row();
        if let Some(r) = copy {
            self.option(hdc, AI_COPY, &r, "Копировать код", false, f.small);
        }
        self.option(hdc, AI_FULL, &full_r, if self.ai_full { "Свернуть" } else { if narrow { "Во весь" } else { "На весь экран" } }, false, f.small);
        self.option(hdc, AI_SETTINGS, &settings_r, if narrow { "\u{2699}" } else { st.as_str() }, false, f.small);
        self.option(hdc, AI_CLEAR, &clear_r, "Очистить", false, f.small);
        if auto_r.right - auto_r.left >= self.s(60) {
            self.checkbox(hdc, AI_AUTO, &auto_r, "ИИ сам включает функции программы", self.settings.ai_auto);
        }
        self.draw_ai_preview(hdc);
    }

    /// Подсвеченный код с номерами строк в прямоугольнике area (без прокрутки, с обрезкой по краю).
    unsafe fn paint_code(&self, hdc: HDC, body: &str, lang: &str, area: RECT) {
        let f = &self.fonts;
        let line_h = self.text_h(hdc, "Ag", f.code, self.s(200)) + self.s(3);
        let gutter_r = area.left + self.s(36);
        let code_l = gutter_r + self.s(8);
        let kws = kws_for(&lang.to_lowercase());
        SaveDC(hdc);
        IntersectClipRect(hdc, area.left, area.top, area.right, area.bottom);
        for (i, line) in body.lines().enumerate() {
            let ly = area.top + self.s(7) + i as i32 * line_h;
            if ly + line_h < area.top {
                continue;
            }
            if ly > area.bottom {
                break;
            }
            let nr = rect(area.left, ly, gutter_r - self.s(6), ly + line_h);
            text(hdc, &(i + 1).to_string(), &nr, f.code, INK3(), DT_RIGHT | DT_VCENTER | DT_SINGLELINE);
            let mut tx = code_l;
            for (tok, t) in hl(line, kws) {
                let w = text_width(hdc, &tok, f.code);
                if tx < area.right && w > 0 {
                    let tr = rect(tx, ly, area.right, ly + line_h);
                    text(hdc, &tok, &tr, f.code, tok_color(t), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
                }
                tx += w;
            }
        }
        RestoreDC(hdc, -1);
    }

    /// Высота «файла» с кодом: шапка всегда, тело — только когда развёрнут.
    unsafe fn code_tile_h(&self, hdc: HDC, body: &str, open: bool) -> i32 {
        let head = self.s(37);
        if !open {
            return head;
        }
        let line_h = self.text_h(hdc, "Ag", self.fonts.code, self.s(200)) + self.s(3);
        head + self.s(1) + body.lines().count().max(1) as i32 * line_h + self.s(14)
    }

    /// Имя файла для блока — «как у IDE»: по языку; для HTML берём <title>, если он есть.
    fn code_file_name(lang: &str, body: &str) -> String {
        let l = lang.trim().to_lowercase();
        let low = body.to_lowercase();
        let is_web = l == "html" || l == "htm" || l == "xhtml" || low.contains("<!doctype") || low.contains("<html");
        if is_web {
            if let Some(t) = between(body, "<title>", "</title>").or_else(|| between(body, "<TITLE>", "</TITLE>")) {
                let slug: String = t
                    .trim()
                    .chars()
                    .map(|c| if c == '\u{2014}' || c == '\u{2013}' { '-' } else { c })
                    .map(|c| if c.is_alphanumeric() { c } else { '-' })
                    .collect::<String>();
                let slug = slug.trim_matches('-').split('-').filter(|s| !s.is_empty()).collect::<Vec<_>>().join("-");
                let slug: String = slug.chars().take(40).collect();
                if !slug.is_empty() {
                    return format!("{slug}.html");
                }
            }
            return "index.html".to_string();
        }
        match l.as_str() {
            "css" | "scss" | "less" => "style.css".to_string(),
            "js" | "javascript" | "mjs" => "script.js".to_string(),
            "ts" | "typescript" => "main.ts".to_string(),
            "rust" | "rs" => "main.rs".to_string(),
            "python" | "py" => "main.py".to_string(),
            "json" => "data.json".to_string(),
            "svg" => "image.svg".to_string(),
            "xml" => "data.xml".to_string(),
            "md" | "markdown" => "README.md".to_string(),
            "sh" | "bash" | "shell" | "zsh" => "run.sh".to_string(),
            "c" => "main.c".to_string(),
            "cpp" | "cc" => "main.cpp".to_string(),
            "csharp" | "cs" => "Program.cs".to_string(),
            "java" => "Main.java".to_string(),
            "go" => "main.go".to_string(),
            "php" => "index.php".to_string(),
            "sql" => "query.sql".to_string(),
            "yaml" | "yml" => "config.yml".to_string(),
            "toml" => "Cargo.toml".to_string(),
            "lua" => "main.lua".to_string(),
            "kt" | "kotlin" => "Main.kt".to_string(),
            "swift" => "main.swift".to_string(),
            _ => {
                if low.contains("<svg") {
                    "image.svg".to_string()
                } else if low.contains("<?xml") {
                    "data.xml".to_string()
                } else if l.is_empty() {
                    "code.txt".to_string()
                } else {
                    format!("code.{l}")
                }
            }
        }
    }

    /// Правая панель полноэкранного чата: живое превью последнего блока кода от ИИ.
    /// Шапка (точка-индикатор, «ПРЕВЬЮ», язык, кнопки), подсвеченный код с номерами строк,
    /// прокрутка колесом мыши; пустое состояние, пока кода нет. Разделитель тянется мышкой.
    unsafe fn draw_ai_preview(&self, hdc: HDC) {
        if !self.side_hidden() {
            return;
        }
        let f = &self.fonts;
        let p = self.ai_prev_rect();
        if p.right - p.left < self.s(140) {
            return;
        }
        card(hdc, &p, CARD(), LINE(), self.s(1));
        let hh = self.s(46);
        let cy = p.top + hh / 2;
        disc(hdc, p.left + self.s(19), cy, self.s(5), ai_accent(), ai_accent());
        let lbl = rect(p.left + self.s(32), p.top, p.left + self.s(32) + self.s(62), p.top + hh);
        text(hdc, "ПРЕВЬЮ", &lbl, f.label, INK2(), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
        // идёт монтаж: живая панель «что сейчас делает ИИ» — прямо вместо превью кода
        let live = montage::LIVE.lock().ok().and_then(|g| g.clone());
        if let Some(lv) = &live {
            let chip_l = p.left + self.s(96);
            let t = "ИИ-МОНТАЖ";
            let lw = text_width(hdc, t, f.label);
            let lr = rect(chip_l, cy - self.s(10), chip_l + lw + self.s(14), cy + self.s(10));
            card(hdc, &lr, CARD_HOVER(), LINE(), 0);
            text(hdc, t, &lr, f.label, ai_accent_soft(), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            self.draw_live_preview(hdc, lv, p, hh);
            self.draw_console_strip(hdc, p);
            self.draw_preview_split(hdc);
            return;
        }
        let data = self.ai_last_code_full();
        match &data {
            Some((lang, code)) => {
                if !lang.is_empty() {
                    let lw = text_width(hdc, &lang.to_uppercase(), f.label);
                    let chip_l = p.left + self.s(96);
                    let lr = rect(chip_l, cy - self.s(10), chip_l + lw + self.s(14), cy + self.s(10));
                    card(hdc, &lr, CARD_HOVER(), LINE(), 0);
                    text(hdc, &lang.to_uppercase(), &lr, f.label, ai_accent_soft(), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                }
                let web_live = webview2::active_visible() && Self::ai_code_web(&lang, code);
                if web_live {
                    // тело панели закрывает дочернее окно WebView2 — код с подсветкой не нужен
                    self.ai_code_max.set(0);
                } else {
                    let body = self.ai_prev_body();
                    let line_h = self.text_h(hdc, "Ag", f.code, self.s(200)) + self.s(3);
                    let total_h = code.lines().count() as i32 * line_h + self.s(18);
                    let area_h = body.bottom - body.top;
                    let max_scroll = (total_h - area_h).max(0);
                    self.ai_code_max.set(max_scroll);
                    let scroll = self.ai_code_scroll.min(max_scroll).max(0);
                    let gutter_r = body.left + self.s(36);
                    let code_l = gutter_r + self.s(8);
                    SaveDC(hdc);
                    IntersectClipRect(hdc, body.left, body.top, body.right, body.bottom);
                    fill(hdc, &body, code_bg());
                    let kws = kws_for(&lang.to_lowercase());
                    for (i, line) in code.lines().enumerate() {
                        let ly = body.top + self.s(9) + i as i32 * line_h - scroll;
                        if ly + line_h < body.top {
                            continue;
                        }
                        if ly > body.bottom {
                            break;
                        }
                        let nr = rect(body.left, ly, gutter_r - self.s(6), ly + line_h);
                        text(hdc, &(i + 1).to_string(), &nr, f.code, INK3(), DT_RIGHT | DT_VCENTER | DT_SINGLELINE);
                        let mut tx = code_l;
                        for (tok, t) in hl(line, kws) {
                            let w = text_width(hdc, &tok, f.code);
                            if tx < body.right && w > 0 {
                                let tr = rect(tx, ly, body.right, ly + line_h);
                                text(hdc, &tok, &tr, f.code, tok_color(t), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
                            }
                            tx += w;
                        }
                    }
                    RestoreDC(hdc, -1);
                    if max_scroll > 0 {
                        let track_h = (body.bottom - body.top) as i64;
                        let thumb_h = ((track_h * area_h as i64 / total_h.max(1) as i64) as i32).max(self.s(24));
                        let thumb_y = body.top + ((track_h - thumb_h as i64) * scroll as i64 / max_scroll.max(1) as i64) as i32;
                        fill(hdc, &rect(p.right - self.s(5), thumb_y, p.right - self.s(3), thumb_y + thumb_h), code_line());
                    }
                }
            }
            None => {
                self.ai_code_max.set(0);
                let mid = rect(p.left, p.top + hh, p.right, p.bottom);
                text(hdc, "</>", &rect(mid.left, mid.top + self.s(64), mid.right, mid.top + self.s(128)), f.big, LINE(), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                let hint = rect(mid.left + self.s(26), mid.top + self.s(132), mid.right - self.s(26), mid.top + self.s(220));
                text(hdc, "Здесь появится живое превью того, что напишет ИИ: код с подсветкой, а веб-страницы — одной кнопкой «Открыть в браузере». Разделитель тянется мышкой.", &hint, f.small, INK3(), DT_CENTER | DT_WORDBREAK | DT_NOPREFIX);
            }
        }
        // футер с действиями во всю ширину (место было пусто) — рисуем, только когда панель широкая и есть код
        if let Some((lang, code)) = &data {
            if p.right - p.left >= self.s(300) {
                let web = Self::ai_code_web(lang, code);
                let (copy, open) = self.ai_prev_btns(web);
                // подложка-футер: чуть плотнее тела, чтобы кнопки читались на стекле
                if let Some(o) = open {
                    self.option(hdc, AI_PCOPY, &copy, "Копировать", false, f.body_b);
                    self.option(hdc, AI_OPENB, &o, "Открыть в браузере", false, f.body_b);
                } else {
                    self.option(hdc, AI_PCOPY, &copy, "Копировать код", false, f.body_b);
                }
            }
        }
        self.draw_preview_split(hdc);
        self.draw_console_strip(hdc, p);
    }

    /// Тонкая полоса консоли под превью: ошибки страницы, чтобы и пользователь, и ИИ видели поломку.
    unsafe fn draw_console_strip(&self, hdc: HDC, p: RECT) {
        let lines = webview2::console_lines();
        let f = &self.fonts;
        let ex = self.ai_console_extra();
        let strip = rect(p.left + 2, p.bottom - 2 - ex, p.right - 2, p.bottom - 2);
        if lines.is_empty() {
            // тихая зелёная полоска — место под превью работает даже без ошибок
            if webview2::active_visible() {
                fill(hdc, &strip, rgb(30, 38, 32));
                let cy = (strip.top + strip.bottom) / 2;
                disc(hdc, strip.left + self.s(12), cy, self.s(3), rgb(110, 210, 150), rgb(110, 210, 150));
                text(hdc, "живое превью · консоль чистая", &rect(strip.left + self.s(21), strip.top, strip.right - self.s(4), strip.bottom), f.small, rgb(150, 225, 180), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            }
            return;
        }
        let warn = lines.iter().filter(|l| l.starts_with("warn:")).count();
        let errs = lines.len() - warn;
        let fill_c = if errs > 0 { rgb(28, 34, 56) } else { rgb(52, 42, 20) };
        fill(hdc, &strip, fill_c);
        let last = lines.last().cloned().unwrap_or_default();
        let msg = last.split_once(':').map(|(_, m)| m.trim().to_string()).unwrap_or(last);
        let dot = if errs > 0 { rgb(139, 168, 248) } else { rgb(235, 190, 110) };
        let cy = (strip.top + strip.bottom) / 2;
        disc(hdc, strip.left + self.s(12), cy, self.s(3), dot, dot);
        let cnt = lines.len();
        let extra = if cnt > 1 { format!("  + ещё {}", cnt - 1) } else { String::new() };
        let t = format!("{msg}{extra}");
        let tx = strip.left + self.s(21);
        text(hdc, &t, &rect(tx, strip.top, strip.right - self.s(4), strip.bottom), f.small, rgb(214, 224, 248), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
    }

    /// Разделитель чат|превью: линия во всю высоту + «захват» при наведении/перетаскивании.
    unsafe fn draw_preview_split(&self, hdc: HDC) {
        let sp = self.ai_split_rect();
        let hov = self.hover == AI_SPLIT || self.ai_split_drag;
        let cx = (sp.left + sp.right) / 2;
        fill(hdc, &rect(cx - self.s(1), sp.top + self.s(8), cx + self.s(1), sp.bottom - self.s(8)), if hov { ai_accent() } else { LINE() });
        if hov {
            let gy = (sp.top + sp.bottom) / 2;
            for dy in [-self.s(9), 0, self.s(9)] {
                disc(hdc, cx, gy + dy, self.s(2), ai_accent(), ai_accent());
            }
        }
    }

    /// Разбить текст на куски: обычный текст и блоки кода (``` … ```).
    /// Возвращает (это_код, текст, метка_языка). Новая модель — один простой проход, без переразбора.
    fn chat_runs(text: &str) -> Vec<(bool, String, String)> {
        let mut out: Vec<(bool, String, String)> = Vec::new();
        let mut rest = text;
        let mut code = false;
        loop {
            match rest.find("```") {
                None => {
                    push_run(&mut out, code, rest);
                    break;
                }
                Some(a) => {
                    push_run(&mut out, code, &rest[..a]);
                    let after = &rest[a + 3..];
                    if code {
                        code = false;
                        rest = after;
                    } else {
                        code = true;
                        // метка языка первой строкой («rust») — короткое слово до перевода строки
                        let (lang, body) = match after.find('\n') {
                            Some(nl) => {
                                let first = after[..nl].trim();
                                let looks_lang = !first.is_empty()
                                    && first.chars().count() <= 16
                                    && first.chars().all(|c| c.is_ascii_alphanumeric() || c == '#' || c == '+' || c == '-' || c == '_');
                                if looks_lang { (first.to_string(), &after[nl + 1..]) } else { (String::new(), after) }
                            }
                            None => (String::new(), after),
                        };
                        // тело кода — до закрывающих ``` или до конца текста
                        match body.find("```") {
                            Some(b) => {
                                out.push((true, body[..b].trim_end().to_string(), lang));
                                code = false;
                                rest = &body[b + 3..];
                            }
                            None => {
                                out.push((true, body.trim_end().to_string(), lang));
                                code = false;
                                rest = "";
                            }
                        }
                    }
                }
            }
        }
        // пустые куски выкидываем, но метки кода схлопываются выше
        out.into_iter().filter(|(c, t, _)| *c || !t.trim().is_empty()).collect()
    }

    /// (язык, код) последнего блока кода от ИИ. Язык — метка после ``` (или "").
    fn ai_last_code_full(&self) -> Option<(String, String)> {
        let msgs = ai::CHAT.lock().ok()?;
        let m = msgs.iter().rev().find(|m| m.role == ai::Role::Ai)?;
        let out = code_blocks_of(&m.text);
        // язык берём от первого блока; склеиваем все
        if out.is_empty() {
            // фоллбэк: «сырой» HTML без кавычек — всё равно покажем как код на случай, если WebView2 недоступен
            return unfenced_web_doc(&m.text).map(|doc| ("html".to_string(), doc));
        }
        let lang = out.iter().find(|(l, _)| !l.is_empty()).map(|(l, _)| l.clone()).unwrap_or_default();
        let code = out.into_iter().map(|(_, c)| c).collect::<Vec<_>>().join("\n\n");
        Some((lang, code))
    }

    /// Полный HTML-документ из веб-кода последнего ответа ИИ (для живого WebView2-превью).
    /// Склеивает html/css/js блоки; если не веб — None (тогда панель показывает подсвеченный код).
    fn ai_web_document(&self) -> Option<String> {
        let msgs = ai::CHAT.lock().ok()?;
        let m = msgs.iter().rev().find(|m| m.role == ai::Role::Ai)?;
        let blocks = code_blocks_of(&m.text);
        if blocks.is_empty() {
            // модель не огородила код кавычками — хотя бы попробуем показать его вместо пустой панели
            unfenced_web_doc(&m.text)
        } else {
            assemble_web_doc(&blocks)
        }
    }

    /// Последний ответ ИИ, в котором был блок кода (``` … ```) — склеенные блоки или None.
    fn ai_last_code(&self) -> Option<String> {
        self.ai_last_code_full().map(|(_, c)| c)
    }

    /// Панель ИИ-монтажа (GDI-часть; кадры рисуются в draw_images). Возвращает, где начинается чат.
    /// Слева — кадры, которые ИИ смотрит, с подписью «что увидел»; справа — этап, к какой модели и какому
    /// серверу обращаемся (и сколько ждём), что ИИ думает, шкала всей записи; снизу — что нашлось / вошло в ролик.
    unsafe fn draw_live(&self, hdc: HDC, lv: &montage::Live) -> i32 {
        let f = &self.fonts;
        let b = self.ai_live_box();
        let pb = self.ai_live_prev();
        let s = |v: i32| self.s(v);
        let kc = |k: u8| match k {
            montage::MK_KILL => RED,
            montage::MK_DEATH => rgb(150, 150, 160),
            montage::MK_WIN => GREEN,
            montage::MK_FIGHT => AMBER,
            montage::MK_HUD => rgb(240, 120, 30),
            9 => rgb(84, 78, 70),
            _ => rgb(230, 226, 214),
        };
        const SHOT: u32 = rgb(236, 230, 216);
        const LOOK: u32 = rgb(96, 168, 232);
        fill(hdc, &pb, rgb(20, 18, 16));
        if !lv.sheet.is_empty() {
            for (k, (_, kind)) in lv.sheet.iter().enumerate().take(8) {
                let c = self.ai_live_cell(k);
                fill(hdc, &c, rgb(34, 31, 27));
                let strip = rect(c.left, c.bottom - s(16), c.right, c.bottom);
                fill(hdc, &strip, if *kind == 0 { rgb(64, 58, 50) } else { kc(*kind) });
                let note = lv.sheet_notes.get(k).cloned().unwrap_or_default();
                let word = if *kind == 0 {
                    "думает…".to_string()
                } else {
                    note.split(':').next().unwrap_or("").trim().to_string()
                };
                let light = matches!(*kind, 0 | 9 | montage::MK_KILL | montage::MK_HUD);
                let tc = if light { rgb(250, 246, 238) } else { rgb(26, 22, 18) };
                text(hdc, &word, &rect(strip.left + s(2), strip.top, strip.right - s(2), strip.bottom), f.small, tc, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            }
        } else if lv.frame.is_none() {
            let t = if lv.done { "" } else { "кадры появятся здесь" };
            text(hdc, t, &pb, f.small, rgb(152, 160, 182), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        }
        let cap = if lv.done {
            ""
        } else if !lv.sheet.is_empty() {
            "кадры, которые ИИ смотрит сейчас, и что он увидел"
        } else if lv.frame.is_some() {
            "кадр, который сейчас смотрит программа"
        } else {
            ""
        };
        text(hdc, cap, &rect(pb.left, pb.bottom + s(2), pb.right, pb.bottom + s(20)), f.small, INK3(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);

        let rx = pb.right + s(14);
        let rr = b.right;
        let mut y = b.top;
        // этап и сколько уже идёт
        let sc = if lv.stage.starts_with('✓') {
            GREEN
        } else if lv.stage.starts_with('⚠') {
            RED
        } else {
            INK()
        };
        let el = lv.started.map(|t| t.elapsed().as_secs()).unwrap_or(0);
        let et = if lv.done || lv.started.is_none() { String::new() } else { format!("идёт {}:{:02}", el / 60, el % 60) };
        let ew = if et.is_empty() { 0 } else { text_width(hdc, &et, f.small) + s(8) };
        text(hdc, &lv.stage, &rect(rx, y, rr - ew, y + s(22)), f.body_b, sc, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        text(hdc, &et, &rect(rr - ew, y, rr, y + s(22)), f.small, INK3(), DT_RIGHT | DT_VCENTER | DT_SINGLELINE);
        y += s(24);
        // к какой модели обращаемся прямо сейчас
        let short = |m: &str| -> String {
            // «kilo-auto/free» — так и пишем; «Qwen/Qwen2.5-VL-72B-Instruct» → «Qwen2.5-VL-72B»
            let last = m.rsplit('/').next().unwrap_or(m);
            let m = if last == "free" || last.len() < 4 { m } else { last };
            m.trim_end_matches(":free").trim_end_matches("-Instruct").to_string()
        };
        let calls: Vec<ai::Call> = ai::CALLS.lock().map(|c| c.clone()).unwrap_or_default();
        if let Some(c) = calls.last() {
            let (dot, line) = match c.state {
                0 => (AMBER, format!("Спрашиваю {} ({}) — жду ответ {} с", short(&c.model), c.srv, c.t0.elapsed().as_secs())),
                1 => (GREEN, format!("Ответила {} ({}) за {:.1} с", short(&c.model), c.srv, c.secs).replace('.', ",")),
                _ => (RED, format!("{} ({}) не ответила: {} — пробую другую", short(&c.model), c.srv, c.why)),
            };
            let q = s(8);
            let my = y + s(9);
            fill(hdc, &rect(rx, my - q / 2, rx + q, my - q / 2 + q), dot);
            text(hdc, &line, &rect(rx + q + s(6), y, rr, y + s(18)), f.small, INK(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);
            y += s(18);
            let prev: Vec<String> = calls
                .iter()
                .rev()
                .skip(1)
                .take(4)
                .map(|c| match c.state {
                    1 => format!("✓ {} {:.0} с", short(&c.model), c.secs),
                    2 => format!("✗ {}: {}", short(&c.model), c.why),
                    _ => format!("… {}", short(&c.model)),
                })
                .collect();
            if !prev.is_empty() {
                text(hdc, &format!("до этого: {}", prev.join(" · ")), &rect(rx, y, rr, y + s(16)), f.small, INK3(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);
            }
            y += s(16);
        } else {
            let t = if lv.done { "" } else { "ИИ ещё не спрашивал — программа сама смотрит запись" };
            text(hdc, t, &rect(rx, y, rr, y + s(18)), f.small, INK3(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            y += s(34);
        }
        // что ИИ думает / что сейчас происходит
        text(hdc, &lv.detail, &rect(rx, y + s(2), rr, y + s(38)), f.small, INK2(), DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS | DT_NOPREFIX);
        y += s(40);
        // прогресс
        let pw = rr - rx;
        fill(hdc, &rect(rx, y, rr, y + s(5)), LINE());
        fill(hdc, &rect(rx, y, rx + (pw as f32 * lv.progress.clamp(0.0, 1.0)) as i32, y + s(5)), GREEN);
        y += s(10);
        // шкала всей записи
        let (ty, tb) = (y, y + s(44));
        fill(hdc, &rect(rx, ty, rr, tb), rgb(28, 25, 22));
        if lv.total > 0.0 {
            let xof = |t: f64| rx + ((t / lv.total).clamp(0.0, 1.0) * (pw - 1) as f64) as i32;
            let h = tb - ty - s(4);
            for (t, v) in &lv.activity {
                let x = xof(*t);
                let bh = (h * (*v as i32).min(10) / 10).max(1);
                fill(hdc, &rect(x, tb - bh, x + 1, tb), rgb(120, 112, 100));
            }
            for (a, z) in &lv.plan {
                fill(hdc, &rect(xof(*a), tb - s(5), xof(*z).max(xof(*a) + 2), tb), GREEN);
            }
            for t in &lv.shots {
                let x = xof(*t);
                fill(hdc, &rect(x, ty, x + s(2).max(2), ty + s(9)), SHOT);
            }
            for (t, k) in &lv.marks {
                let x = xof(*t);
                fill(hdc, &rect(x, ty + s(7), x + s(2), tb), kc(*k));
            }
            for t in &lv.look {
                let x = xof(*t);
                fill(hdc, &rect(x - 1, ty, x + 2, ty + s(4)), LOOK);
                fill(hdc, &rect(x - 1, tb - s(4), x + 2, tb), LOOK);
            }
        }
        // подписи цветов
        let mut lx = rx;
        let (ly0, ly1) = (tb + s(1), tb + s(17));
        for (t, c) in [
            ("убийство", RED),
            ("выстрел", SHOT),
            ("ИИ смотрит", LOOK),
            ("в ролике", GREEN),
            ("надпись", rgb(240, 120, 30)),
            ("смерть", rgb(150, 150, 160)),
            ("бой", AMBER),
        ] {
            let q = s(7);
            let my = (ly0 + ly1) / 2;
            if lx + q + s(4) + text_width(hdc, t, f.small) > rr {
                break;
            }
            fill(hdc, &rect(lx, my - q / 2, lx + q, my - q / 2 + q), c);
            lx += q + s(4);
            text(hdc, t, &rect(lx, ly0, rr, ly1), f.small, INK3(), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
            lx += text_width(hdc, t, f.small) + s(12);
        }
        // снизу во всю ширину: что нашлось (или что вошло в ролик)
        let fy = b.bottom - s(22);
        hline_dotted(hdc, b.left, b.right, fy - s(2), LINE(), s(3));
        if !lv.found.is_empty() {
            let head = if lv.plan.is_empty() { "Нашёл:" } else { "В ролике:" };
            let hw = text_width(hdc, head, f.label) + s(8);
            text(hdc, head, &rect(b.left, fy, b.left + hw, b.bottom), f.label, INK(), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
            let mut x = b.left + hw;
            for (k, (t, kind, what)) in lv.found.iter().enumerate() {
                let label = if lv.plan.is_empty() {
                    let ts = t.max(0.0) as u64;
                    format!("{}:{:02} {}", ts / 60, ts % 60, what)
                } else {
                    format!("{}) {}", k + 1, what)
                };
                let label: String = label.chars().take(38).collect();
                let w = text_width(hdc, &label, f.small) + s(16);
                if x + w > b.right {
                    let more = format!("и ещё {}", lv.found.len() - k);
                    text(hdc, &more, &rect(x, fy, b.right, b.bottom), f.small, INK3(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
                    break;
                }
                let q = s(6);
                let my = (fy + b.bottom) / 2;
                fill(hdc, &rect(x, my - q / 2, x + q, my - q / 2 + q), kc(*kind));
                text(hdc, &label, &rect(x + q + s(4), fy, x + w, b.bottom), f.small, INK2(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
                x += w;
            }
        } else {
            let t = if lv.done { "" } else { "Здесь появится, что нашлось: убийства, победы — с секундами" };
            text(hdc, t, &rect(b.left, fy, b.right, b.bottom), f.small, INK3(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        }
        let y = b.bottom + s(6);
        hline_dotted(hdc, b.left, b.right, y, LINE(), s(3));
        y + s(2)
    }

    /// Превью при монтаже: всё, что делает ИИ, прямо в правой панели.
    unsafe fn draw_live_preview(&self, hdc: HDC, lv: &montage::Live, p: RECT, hh: i32) {
        let f = &self.fonts;
        let s = |v: i32| self.s(v);
        let kc = |k: u8| match k {
            montage::MK_KILL => RED,
            montage::MK_DEATH => rgb(150, 150, 160),
            montage::MK_WIN => GREEN,
            montage::MK_FIGHT => AMBER,
            montage::MK_HUD => rgb(240, 120, 30),
            9 => rgb(84, 78, 70),
            _ => rgb(230, 226, 214),
        };
        const SHOT: u32 = rgb(236, 230, 216);
        const LOOK: u32 = rgb(96, 168, 232);

        let ex = self.ai_console_extra();
        let body = rect(p.left + 2, p.top + hh + 1, p.right - 2, p.bottom - 2 - ex);
        fill(hdc, &body, rgb(20, 18, 16));

        // слева — кадр(ы), которые ИИ смотрит прямо сейчас
        let pb = self.ai_prev_live_prev(p, hh);
        if !lv.sheet.is_empty() {
            for (k, (_, kind)) in lv.sheet.iter().enumerate().take(8) {
                let c = self.ai_prev_live_cell(pb, k);
                fill(hdc, &c, rgb(34, 31, 27));
                let strip = rect(c.left, c.bottom - s(16), c.right, c.bottom);
                fill(hdc, &strip, if *kind == 0 { rgb(64, 58, 50) } else { kc(*kind) });
                let note = lv.sheet_notes.get(k).cloned().unwrap_or_default();
                let word = if *kind == 0 {
                    "думает…".to_string()
                } else {
                    note.split(':').next().unwrap_or("").trim().to_string()
                };
                let light = matches!(*kind, 0 | 9 | montage::MK_KILL | montage::MK_HUD);
                let tc = if light { rgb(250, 246, 238) } else { rgb(26, 22, 18) };
                text(hdc, &word, &rect(strip.left + s(2), strip.top, strip.right - s(2), strip.bottom), f.small, tc, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            }
        } else if lv.frame.is_none() {
            let t = if lv.done { "" } else { "кадры появятся здесь" };
            text(hdc, t, &pb, f.small, rgb(152, 160, 182), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        }
        let cap = if lv.done {
            ""
        } else if !lv.sheet.is_empty() {
            "кадры, которые ИИ смотрит сейчас"
        } else if lv.frame.is_some() {
            "кадр, который сейчас смотрит программа"
        } else {
            ""
        };
        text(hdc, cap, &rect(pb.left, pb.bottom + s(3), pb.right, pb.bottom + s(17)), f.small, INK3(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);

        // справа — этап, модель, прогресс по записи
        let rx = pb.right + s(14);
        let rr = body.right - s(12);
        let mut y = body.top + s(4);
        let sc = if lv.stage.starts_with('✓') {
            GREEN
        } else if lv.stage.starts_with('⚠') {
            RED
        } else {
            rgb(244, 247, 255)
        };
        let el = lv.started.map(|t| t.elapsed().as_secs()).unwrap_or(0);
        let et = if lv.done || lv.started.is_none() { String::new() } else { format!("идёт {}:{:02}", el / 60, el % 60) };
        let ew = if et.is_empty() { 0 } else { text_width(hdc, &et, f.small) + s(8) };
        text(hdc, &lv.stage, &rect(rx, y, rr - ew, y + s(22)), f.body_b, sc, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        text(hdc, &et, &rect(rr - ew, y, rr, y + s(22)), f.small, rgb(152, 160, 182), DT_RIGHT | DT_VCENTER | DT_SINGLELINE);
        y += s(26);
        // к какой модели ИИ стучится прямо сейчас
        let short = |m: &str| -> String {
            let last = m.rsplit('/').next().unwrap_or(m);
            let m = if last == "free" || last.len() < 4 { m } else { last };
            m.trim_end_matches(":free").trim_end_matches("-Instruct").to_string()
        };
        let calls: Vec<ai::Call> = ai::CALLS.lock().map(|c| c.clone()).unwrap_or_default();
        if let Some(c) = calls.last() {
            let (dot, line) = match c.state {
                0 => (AMBER, format!("Спрашиваю {} — жду ответ {} с", short(&c.model), c.t0.elapsed().as_secs())),
                1 => (GREEN, format!("Ответила {} за {:.1} с", short(&c.model), c.secs).replace('.', ",")),
                _ => (RED, format!("{} не ответила — пробую другую", short(&c.model))),
            };
            let q = s(8);
            let my = y + s(6);
            fill(hdc, &rect(rx, my, rx + q, my + q), dot);
            text(hdc, &line, &rect(rx + q + s(6), y, rr, y + s(20)), f.small, rgb(210, 204, 192), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            y += s(20);
        } else {
            let t = if lv.done { "" } else { "ИИ ещё не спрашивал — программа сама смотрит запись" };
            text(hdc, t, &rect(rx, y, rr, y + s(18)), f.small, rgb(152, 160, 182), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            y += s(22);
        }
        // что происходит / что решил ИИ
        text(hdc, &lv.detail, &rect(rx, y, rr, y + s(56)), f.small, rgb(214, 209, 198), DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS | DT_NOPREFIX);
        y += s(58);
        // тонкая полоса прогресса по записи
        let pw = rr - rx;
        fill(hdc, &rect(rx, y, rr, y + s(5)), rgb(64, 58, 50));
        fill(hdc, &rect(rx, y, rx + (pw as f32 * lv.progress.clamp(0.0, 1.0)) as i32, y + s(5)), GREEN);
        y += s(12);
        // лента всей записи: активность, план, выстрелы, «ИИ смотрит», надписи, смерть, бой
        let ty = y;
        let tb = (body.bottom - s(30)).min(y + s(46));
        if tb - ty > s(14) {
            fill(hdc, &rect(rx, ty, rr, tb), rgb(28, 25, 22));
            if lv.total > 0.0 {
                let xof = |t: f64| rx + ((t / lv.total).clamp(0.0, 1.0) * (pw - 1) as f64) as i32;
                let h = tb - ty - s(4);
                for (t, v) in &lv.activity {
                    let x = xof(*t);
                    let bh = (h * (*v as i32).min(10) / 10).max(1);
                    fill(hdc, &rect(x, tb - bh, x + 1, tb), rgb(120, 112, 100));
                }
                for (a, z) in &lv.plan {
                    fill(hdc, &rect(xof(*a), tb - s(5), xof(*z).max(xof(*a) + 2), tb), GREEN);
                }
                for t in &lv.shots {
                    let x = xof(*t);
                    fill(hdc, &rect(x, ty, x + s(2).max(2), ty + s(9)), SHOT);
                }
                for (t, k) in &lv.marks {
                    let x = xof(*t);
                    fill(hdc, &rect(x, ty + s(7), x + s(2), tb), kc(*k));
                }
                for t in &lv.look {
                    let x = xof(*t);
                    fill(hdc, &rect(x - 1, ty, x + 2, ty + s(4)), LOOK);
                    fill(hdc, &rect(x - 1, tb - s(4), x + 2, tb), LOOK);
                }
            }
        }
        // снизу во всю ширину: что нашлось / что вошло в ролик
        let fy = body.bottom - s(20);
        hline_dotted(hdc, body.left, body.right, fy - s(2), rgb(58, 52, 44), s(3));
        if !lv.found.is_empty() {
            let head = if lv.plan.is_empty() { "Нашёл:" } else { "В ролике:" };
            let hw = text_width(hdc, head, f.label) + s(8);
            text(hdc, head, &rect(body.left + s(10), fy, body.left + s(10) + hw, body.bottom - s(2)), f.label, rgb(244, 247, 255), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
            let mut x = body.left + s(10) + hw;
            for (k, (t, kind, what)) in lv.found.iter().enumerate() {
                let label = if lv.plan.is_empty() {
                    let ts = t.max(0.0) as u64;
                    format!("{}:{:02} {}", ts / 60, ts % 60, what)
                } else {
                    format!("{}) {}", k + 1, what)
                };
                let label: String = label.chars().take(34).collect();
                let w = text_width(hdc, &label, f.small) + s(14);
                if x + w > body.right {
                    let more = format!("и ещё {}", lv.found.len() - k);
                    text(hdc, &more, &rect(x, fy, body.right - s(6), body.bottom - s(2)), f.small, rgb(152, 160, 182), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
                    break;
                }
                let q = s(6);
                let my = (fy + body.bottom - s(2)) / 2;
                fill(hdc, &rect(x, my - q / 2, x + q, my - q / 2 + q), kc(*kind));
                text(hdc, &label, &rect(x + q + s(4), fy, x + w, body.bottom - s(2)), f.small, rgb(214, 209, 198), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
                x += w + s(6);
            }
        } else {
            let t = if lv.done { "" } else { "Здесь появится, что нашлось: убийства, победы — с секундами" };
            text(hdc, t, &rect(body.left + s(10), fy, body.right - s(10), body.bottom - s(2)), f.small, rgb(152, 160, 182), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        }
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
        let ir = rect(self.cl(), self.y(168), self.cr(), self.y(204));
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

        {
            let list = self.ai_models();
            self.label(
                hdc,
                &if list.is_empty() && pi == 0 {
                    "ШАГ 3 — МОДЕЛЬ (ГРУЖУ СПИСОК БЕСПЛАТНЫХ…)".to_string()
                } else if list.is_empty() {
                    "ШАГ 3 — МОДЕЛЬ (СПИСОК ПОЯВИТСЯ ПОСЛЕ КЛЮЧА)".to_string()
                } else if pi == 0 {
                    format!("ШАГ 3 — МОДЕЛЬ · БЕЗ КЛЮЧА И БЕСПЛАТНО: {}", list.len())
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
                if pi == 0 {
                    "Авто — DeepSeek V4.1 → GPT-OSS 120B → Qwen 397B… (занята — беру следующую)".to_string()
                } else {
                    "Авто — самая сильная из доступных (советую)".to_string()
                }
            } else {
                let n = list.iter().position(|m| *m == self.settings.ai_model).map_or(String::new(), |i| format!("  ({}/{})", i + 1, list.len()));
                format!("{}{}", ai::model_label(&self.settings.ai_model), n)
            };
            let mr = rect(mb.left + self.s(12), mb.top, mb.right - self.s(12), mb.bottom);
            text(hdc, &name, &mr, f.body, INK(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            self.option(hdc, AI_MREFRESH, &self.ai_mrefresh_rect(), "Обновить список", false, f.small);
        }
        let hr = rect(self.cl(), self.y(398), self.cr(), self.y(424));
        text(
            hdc,
            if pi == 0 {
                "Лимит ~2 запроса в минуту на модель, но моделей много: занята одна — сразу отвечает следующая."
            } else {
                "Лимит есть даже у бесплатных (обычно сотни запросов в день). Кончился — выбери другого провайдера."
            },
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
        let gh_l = self.ai_back_rect().right + self.s(14);
        let gh_r = rect(gh_l, self.y(502), self.cr(), self.y(544));
        let has_gh = !self.settings.ai_github.trim().is_empty();
        let gh_t = if has_gh {
            "✓ GitHub подключён: ИИ читает репозитории, issues и PR. Ключ хранится только на этом ПК и уходит только в api.github.com."
        } else {
            "GitHub (необязательно): вставь токен — и ИИ сможет читать репозитории, issues и PR. Ключ хранится только на этом ПК. Вставить можно и прямо в чат (ghp_…)."
        };
        text(hdc, gh_t, &gh_r, f.small, if has_gh { GREEN } else { INK3() }, DT_LEFT | DT_VCENTER | DT_WORDBREAK);
        self.option(hdc, AI_GHPASTE, &self.ai_gh_paste_rect(), "Вставить токен", false, f.small);
        if has_gh {
            self.option(hdc, AI_GHCLEAR, &self.ai_gh_clear_rect(), "Убрать", false, f.small);
        }
    }

    /// Вкладка «Помощник»: живой помощник в углу игры — всё на виду, один экран, ничего не спрятано.
    unsafe fn draw_assistant(&self, hdc: HDC) {
        let f = &self.fonts;
        let lcw = self.asst_lcw();
        self.label(hdc, "ПОМОЩНИК В УГЛУ ИГРЫ", 92);
        let asst_on = self.settings.x("asst_off") != "1";
        self.checkbox(hdc, ASST_EN, &self.asst_en_rect(), "Помощник на экране во время игры", asst_on);
        let has_skin = self.rbx.avatar_full.is_some();
        let use_skin = self.settings.x("asst_skin") != "0"; // по умолчанию включён
        self.checkbox(hdc, ASST_SKIN, &self.asst_skin_rect(), if has_skin {
            "Мой скин из Roblox — один в один (как в игре)"
        } else {
            "Мой скин из Roblox (подтянется после загрузки профиля)"
        }, use_skin && has_skin);
        let asst_hide = self.settings.x("asst_rec") == "1"; // по умолчанию помощник ОСТАЁТСЯ в записи
        self.checkbox(hdc, ASST_HIDE, &self.asst_hide_rect(), "Прятать помощника во время записи", asst_hide);
        let asst_shot = self.settings.x("asst_shot") == "1"; // и на скриншоте тоже
        self.checkbox(hdc, ASST_SHOT, &self.asst_shot_rect(), "Прятать помощника во время скриншота", asst_shot);

        self.label2(hdc, "ЖИВОСТЬ", CX, 206, lcw);
        let bubble = self.settings.x("asst_bubble") != "0"; // облачко с мыслями
        self.checkbox(hdc, ASST_BUBBLE, &self.asst_bubble_rect(), "Облачко над головой: мысли и ответы ИИ", bubble);
        let fx = self.settings.x("asst_fx") != "0"; // искры/ноты/конфетти
        self.checkbox(hdc, ASST_FX, &self.asst_fx_rect(), "Искры, ноты и конфетти", fx);

        self.label2(hdc, "ИИ И ИГРА", CX, 310, lcw);
        let kill = self.settings.x("asst_kill") == "1"; // по умолчанию выключено
        self.checkbox(hdc, ASST_KILL, &self.asst_kill_rect(), "Следить за лентой убийств (ИИ)", kill);
        self.option(hdc, ASST_KRESET, &self.asst_kreset_rect(), "Сбросить счётчик", false, f.small);
        let kills = self.settings.x("asst_kills").parse::<u64>().unwrap_or(0);
        let note = if kill {
            format!("Раз в пару секунд — маленький снимок игры (только когда окно игры на экране). ИИ читает ленту убийств; при твоём убийстве помощник радуется и говорит фразу. Замечено: {kills}. Данные уходят твоему провайдеру ИИ.")
        } else {
            "Помощник заметит твоё убийство в ленте и порадуется. Нужен ключ ИИ или бесплатные модели с картинками; снимок — раз в пару секунд, только когда игра на экране.".to_string()
        };
        text(hdc, &note, &self.asst_kill_note_rect(), f.small, INK3(), DT_LEFT | DT_WORDBREAK);

        self.label2(hdc, "ПРОЗРАЧНОСТЬ", CX, 412, lcw);
        let alpha_i = self.settings.x("asst_alpha").parse::<u8>().unwrap_or(0).min(3) as usize;
        for (i, n) in ["100%", "85%", "70%", "50%"].iter().enumerate() {
            self.option(hdc, ASST_A0 + i as u32, &self.asst_alpha_rect(i), n, alpha_i == i, f.small);
        }
        self.label2(hdc, "РАЗМЕР", CX, 470, lcw);
        let asst_sz = self.settings.x("asst_size").parse::<u8>().unwrap_or(1).min(2);
        for (i, n) in ["Маленький", "Средний", "Большой"].iter().enumerate() {
            self.option(hdc, ASST_SZ0 + i as u32, &self.asst_size_rect(i), n, asst_sz as usize == i, f.small);
        }
        self.label2(hdc, "КУДА СТАВИТЬ", CX, 532, lcw);
        let asst_cn = self.settings.x("asst_corner").parse::<u8>().unwrap_or(0).min(3);
        for (i, n) in ["↗", "↖", "↘", "↙"].iter().enumerate() {
            self.option(hdc, ASST_COR0 + i as u32, &self.asst_corner_rect(i), n, asst_cn as usize == i, f.body_b);
        }

        // правая колонка: живой предпросмотр + как он живёт
        self.label2(hdc, "ПРЕДПРОСМОТР", self.asst_rc_x(), 92, self.asst_rcw());
        let pr = self.asst_prev_rect();
        card(hdc, &pr, CARD(), LINE(), 0);
        let mut drew = false;
        if let Some(src_img) = self.rbx.avatar_full.as_ref() {
            let key = (src_img.w, src_img.h, src_img.px.len());
            {
                let mut slot = self.asst_prev.borrow_mut();
                if slot.as_ref().map(|(k, _)| *k != key).unwrap_or(true) {
                    *slot = Some((key, src_img.fit(152, 152)));
                }
            }
            if let Some((_, img)) = self.asst_prev.borrow().as_ref() {
                blit_rgba(hdc, pr.left + (pr.right - pr.left - img.w) / 2, pr.top + self.s(8), img);
                drew = true;
            }
        }
        let cap_r = rect(pr.left + self.s(6), pr.bottom - self.s(26), pr.right - self.s(6), pr.bottom - self.s(4));
        let head = if drew { "Это ты — точь-в-точь как в игре." } else { "Скин подтянется после входа в Roblox." };
        text(hdc, head, &cap_r, f.small, INK2(), DT_CENTER | DT_SINGLELINE | DT_VCENTER);

        let body = "Помощник показывается только поверх игры, кликается насквозь, в игру ничего не встраивает — бана нет. Он живёт сам: дышит и покачивается, машет рукой, танцует, радуется записям и ответам ИИ, думает, пока ИИ соображает («Думаю…»), волнуется при просадке FPS. Облачко говорит твоими же событиями — от записи до твоих убийств.";
        text(hdc, body, &self.asst_body_rect(), f.small, INK2(), DT_LEFT | DT_WORDBREAK);

        let kills2 = self.settings.x("asst_kills").parse::<u64>().unwrap_or(0);
        let cnt = format!("Убийств замечено за всё время: {kills2}");
        text(hdc, &cnt, &self.asst_count_rect(), f.small, INK3(), DT_LEFT | DT_SINGLELINE | DT_VCENTER);
        self.option(hdc, ASST_SAY, &self.asst_say_rect(), "Скажи что-нибудь", false, f.small);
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
        // итоговая строка под всем: прицел — безопасно, скины — нет
        let msg = if !self.xh_msg.is_empty() {
            self.xh_msg.clone()
        } else {
            "Прицел и помощник — прозрачные окна поверх игры, в неё ничего не встраивается: бана нет. \
             Скинуть оружие так не выйдет: оружие — часть сервера игры, только чит → бан. Картинка работает в прицеле и курсоре."
                .to_string()
        };
        let mc = if self.xh_msg.starts_with('✓') { GREEN } else { INK2() };
        let tr = rect(self.cl(), self.y(572), self.cr(), self.y(572) + self.s(40));
        text(hdc, &msg, &tr, f.small, mc, DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);
    }

    /// Вкладка «Оружие»: колесо мыши переключает оружие (в игре нажимается цифра 1..N), круг на экране.
    unsafe fn draw_weapons(&self, hdc: HDC) {
        let f = &self.fonts;
        self.label(hdc, "ОРУЖИЕ НА КОЛЁСИКЕ МЫШИ", 96);
        let on = weapons::ENABLED.load(Relaxed);
        self.checkbox(hdc, WG_EN, &self.wg_chk_rect(0), "Колесо мыши переключает оружие (в игру уходит «1»…«9»)", on);
        self.checkbox(hdc, WG_GAME, &self.wg_chk_rect(1), "Только в игре — в других программах колесо как обычно", weapons::ONLY_GAME.load(Relaxed));
        self.checkbox(hdc, WG_SWALLOW, &self.wg_chk_rect(2), "Колесо не приближает камеру — только меняет оружие", weapons::SWALLOW.load(Relaxed));
        self.checkbox(hdc, WG_HUD, &self.wg_chk_rect(3), "Круг с оружием слева внизу экрана", weapons::SHOW_HUD.load(Relaxed));
        // живой круг справа — ровно то, что будет на экране в игре
        let pr = self.wg_preview_rect();
        {
            let slots = self.wg_slots();
            let sel = weapons::SELECTED.load(Relaxed).min(slots - 1);
            let mut icons = [0u8; 9];
            for (i, ic) in icons.iter_mut().enumerate() {
                *ic = weapons::ICONS[i].load(Relaxed).min(weapons::WEAPON_COUNT as u8 - 1);
            }
            let sc = (self.scale * 0.9).max(0.5);
            let key = (slots, sel, icons, (sc * 100.0) as i32 * 2 + dark() as i32);
            let mut slot = self.wg_prev.borrow_mut();
            if slot.as_ref().map(|(k, _)| *k != key).unwrap_or(true) {
                *slot = Some((key, weapons::render(sc, slots, sel, &icons)));
            }
            if let Some((_, img)) = slot.as_ref() {
                blit_rgba(hdc, (pr.left + pr.right - img.w) / 2, (pr.top + pr.bottom - img.h) / 2, img);
            }
        }
        // подпись под живым кругом справа
        let cap = if !on {
            "выключено".to_string()
        } else if self.game.name.is_empty() && weapons::ONLY_GAME.load(Relaxed) {
            "ждёт игру".to_string()
        } else {
            format!("сейчас: {}", self.wg_slots().min(weapons::SELECTED.load(Relaxed) + 1))
        };
        text(hdc, &cap, &rect(pr.left, pr.bottom - self.s(2), pr.right, pr.bottom + self.s(16)), f.small, INK2(), DT_CENTER | DT_SINGLELINE | DT_VCENTER);

        self.label(hdc, "СКОЛЬКО ОРУЖИЯ В КРУГЕ (2–9)", 240);
        let slots = self.wg_slots();
        self.option(hdc, WG_MINUS, &self.wg_minus_rect(), "−", false, f.key);
        text(hdc, &slots.to_string(), &self.wg_count_rect(), f.key, INK(), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        self.option(hdc, WG_PLUS, &self.wg_plus_rect(), "+", false, f.key);
        let hr = self.r(CX + 160, 258, self.cw() - 160 - 214, 46);
        text(
            hdc,
            "Колесо вниз — следующее оружие, вверх — предыдущее. Сколько слотов в игре, столько и ставь (в Roblox обычно 3–5).",
            &hr,
            f.small,
            INK2(),
            DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS,
        );

        self.label(hdc, "ЧТО В ЯЧЕЙКАХ · НАЖМИ НА ЯЧЕЙКУ, ЧТОБЫ СМЕНИТЬ ЗНАЧОК", 316);
        let sel = weapons::SELECTED.load(Relaxed).min(slots - 1) as usize;
        for i in 0..slots as usize {
            let r = self.wg_cell_rect(i);
            let hov = self.hover == WG_SLOT0 + i as u32;
            let cur = weapons::ICONS[i].load(Relaxed).min((weapons::WEAPON_COUNT - 1) as u8) as usize;
            let is_sel = i == sel;
            card(hdc, &r, if is_sel { SEL() } else if hov { CARD_HOVER() } else { CARD() }, LINE(), 0);
            if is_sel {
                self.glow(&r, 10, GLOW(), if dark() { 0.35 } else { 0.2 });
            }
            let fg = if is_sel { SEL_TEXT() } else { INK() };
            let kb = self.s(20);
            let kr = rect(r.left + self.s(7), r.top + self.s(7), r.left + self.s(7) + kb, r.top + self.s(7) + kb);
            disc(hdc, (kr.left + kr.right) / 2, (kr.top + kr.bottom) / 2, kb / 2, if is_sel { SEL_HOVER() } else { CARD_OFF() }, if is_sel { SEL_HOVER() } else { CARD_OFF() });
            text(hdc, &(i + 1).to_string(), &kr, f.small, fg, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            let isz = self.s(54);
            {
                let mut cache = self.wg_icons.borrow_mut();
                let key = (cur as u8, is_sel, isz * 2 + dark() as i32);
                if !cache.iter().any(|(k, _)| *k == key) {
                    cache.push((key, weapons::render_icon(isz, cur as u8, is_sel)));
                }
                if let Some((_, img)) = cache.iter().find(|(k, _)| *k == key) {
                    blit_rgba(hdc, (r.left + r.right - isz) / 2, r.top + self.s(14), img);
                }
            }
            let nr = rect(r.left + self.s(4), r.bottom - self.s(22), r.right - self.s(4), r.bottom - self.s(4));
            text(hdc, weapons::WEAPONS[cur], &nr, f.small, fg, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        }
        let ny = if slots > 5 { 540 } else { 440 };
        text(
            hdc,
            "Колесо просто нажимает цифру 1–9 — как будто ты сам. В игру ничего не внедряется, античит это не трогает. \
             Круг на экране прозрачный для мыши: сквозь него можно кликать.",
            &self.row(ny, 40),
            f.small,
            INK3(),
            DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS,
        );
    }

    /// Где рисуется живой круг на вкладке «Оружие» (справа вверху).
    fn wg_preview_rect(&self) -> RECT {
        self.r(CX + self.cw() - 196, 104, 196, 196)
    }

    /// Вкладка «Безопасность»: вирусы и майнеры, карантин, удаление программ.
    unsafe fn draw_security(&self, hdc: HDC) {
        let f = &self.fonts;
        self.label(hdc, "ЗАЩИТА ОТ ВИРУСОВ И МАЙНЕРОВ", 96);
        for (i, t) in ["Проверка на вирусы и майнеры", "Программы на компьютере"].iter().enumerate() {
            self.option(hdc, SEC_VIEW0 + i as u32, &self.sec_view_rect(i), t, self.sec_view as usize == i, f.body_b);
        }
        let msg_col = |m: &str| {
            if m.starts_with('✓') {
                if dark() { rgb(140, 235, 170) } else { rgb(30, 130, 70) }
            } else if m.starts_with("Не ") || m.starts_with('⚠') {
                RED
            } else {
                INK()
            }
        };
        if self.sec_view == 0 {
            let scanning = self.sec_scanning;
            self.action_btn(hdc, SEC_SCAN, &self.sec_btn_rect(0), if scanning { "Проверяю…" } else { "▶ Начать проверку" }, !scanning);
            let dbusy = security::DEFENDER_BUSY.load(Relaxed);
            self.option(hdc, SEC_DEFENDER, &self.sec_btn_rect(1), if dbusy { "Защитник проверяет…" } else { "+ Защитником Windows" }, dbusy, f.body_b);
            let high = self.sec_threats.iter().filter(|t| t.high).count();
            if high > 0 {
                self.action_btn(hdc, SEC_DELALL, &self.sec_btn_rect(2), &format!("Убрать всё опасное ({high})"), true);
            }
            let qn = self.sec_quarantine_n as u64;
            let qt = if qn == 0 {
                "Карантин пуст. Всё, что убираешь, сначала попадает туда — можно вернуть.".to_string()
            } else {
                format!("В карантине: {qn} {} — можно вернуть", plural(qn, "файл", "файла", "файлов"))
            };
            text(hdc, &qt, &self.row(202, 24), f.small, INK2(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            if qn > 0 {
                self.option(hdc, SEC_RESTORE, &self.sec_q_rect(0), "Вернуть всё", false, f.small);
                self.option(hdc, SEC_PURGE, &self.sec_q_rect(1), "Удалить навсегда", false, f.small);
            }
            if self.sec_threats.is_empty() {
                let body = if scanning {
                    let phase = security::SCAN_PHASE.load(Relaxed).clamp(1, security::SCAN_PHASES) as usize;
                    let now = security::SCAN_NOW.load(Relaxed);
                    let dots = "…".chars().cycle().take((self.ticks % 3) as usize + 1).collect::<String>();
                    format!(
                        "Фаза {}/{}: {}{dots}\nУже проверено объектов в этой фазе: {now}.\n\
                         Пока идёт проверка, я смотрю не только файлы, но и поведение: кто грузит процессор на 90%+, \
                         кто открывает соединения на порты майнинга, чей запуск подменён в автозагрузке и у Защитника.\n\
                         Обычно 5–20 секунд.",
                        phase,
                        security::SCAN_PHASES,
                        security::SCAN_PHASE_NAMES[phase - 1]
                    )
                } else if self.sec_scanned {
                    "✓ Ничего подозрительного не нашёл. Майнеры часто прячутся, пока открыт диспетчер задач, — \
                     эта проверка смотрит на нагрузку сама, так что прятаться им бесполезно. Для полной уверенности нажми \
                     «+ Защитником Windows»."
                        .to_string()
                } else {
                    "Что проверяется:\n\
                     • процессы — имена и командные строки майнеров (xmrig, nicehash, stratum…), кто грузит процессор почти на 100%;\n\
                     • автозагрузка, задания планировщика и службы — что запускается само;\n\
                     • соединения с майнинг-пулами (типичные порты);\n\
                     • приёмы маскировки: hosts, подмена диспетчера задач и «Userinit», запрет проверки Защитнику (целый диск, AppData);\n\
                     • глубокий анализ: Temp, Downloads и Рабочий стол — имена и содержимое исполняемых файлов (до 6000): \
                     есть ли внутри код подключения к пулу.\n\
                     Ничего не удаляется само: перед каждым действием программа объяснит, что и зачем, и спросит разрешения."
                        .to_string()
                };
                let col = if body.starts_with('✓') { msg_col(body.as_str()) } else { INK2() };
                text(hdc, &body, &self.row(244, 172), f.small, col, DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);
                if !scanning && self.sec_scanned && !self.sec_stats.is_empty() {
                    let st = format!("Проверено за {:.1} с: {}.", self.sec_elapsed as f64 / 1000.0, self.sec_stats.join(" · "));
                    text(hdc, &st, &self.row(424, 16), f.small, INK3(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
                }
                if !scanning && self.sec_scanned {
                    self.option(hdc, SEC_AI, &self.sec_ai_rect(), "🤖 Спросить ИИ про проверку", false, f.small);
                }
            } else {
                self.label(hdc, &format!("НАШЛОСЬ: {} · ОПАСНЫХ: {high}", self.sec_threats.len()), 232);
                for (i, t) in self.sec_threats.iter().take(SEC_ROWS).enumerate() {
                    let r = self.sec_threat_rect(i);
                    let bg = if t.high {
                        if dark() { rgb(38, 47, 68) } else { rgb(230, 237, 252) }
                    } else {
                        CARD()
                    };
                    card(hdc, &r, bg, LINE(), 0);
                    fill(hdc, &rect(r.left + self.s(6), r.top + self.s(9), r.left + self.s(10), r.bottom - self.s(9)), if t.high { RED } else { AMBER });
                    let br = self.sec_row_btn_rect(i);
                    let tx = r.left + self.s(18);
                    let tr = br.left - self.s(10);
                    text(hdc, &t.title, &rect(tx, r.top + self.s(3), tr, r.top + self.s(20)), f.body_b, INK(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
                    text(hdc, &t.where_, &rect(tx, r.top + self.s(19), tr, r.top + self.s(32)), f.small, INK2(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_PATH_ELLIPSIS);
                    text(hdc, &t.why, &rect(tx, r.top + self.s(31), tr, r.bottom - self.s(1)), f.small, INK3(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
                    let btn = match &t.act {
                        security::Act::Info(_) => "Что делать",
                        security::Act::Elevated(_) => "Исправить",
                        _ => "В карантин",
                    };
                    self.option(hdc, SEC_DEL0 + i as u32, &br, btn, false, f.small);
                }
                if self.sec_scanned {
                    self.option(hdc, SEC_AI, &self.sec_ai_rect(), &format!("🤖 Спросить ИИ про находки ({})", self.sec_threats.len()), false, f.small);
                }
            }
            if !self.sec_msg.is_empty() {
                let my = if self.sec_threats.is_empty() { 574 } else { 586 };
                text(hdc, &self.sec_msg, &self.row(my, 28), f.small, msg_col(self.sec_msg.as_str()), DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);
            }
        } else {
            let n = self.sec_apps.len() as u64;
            let head = if !self.sec_apps_loaded {
                "Читаю список программ…".to_string()
            } else {
                format!("Установлено: {n} {} · сверху самые большие · выбери и нажми «Удалить»", plural(n, "программа", "программы", "программ"))
            };
            text(hdc, &head, &self.r(CX, 154, self.cw() - 80, 24), f.small, INK2(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            if self.sec_apps.len() > APP_ROWS {
                self.option(hdc, SEC_UP, &self.sec_page_rect(0), "▲", false, f.small);
                self.option(hdc, SEC_DOWN, &self.sec_page_rect(1), "▼", false, f.small);
            }
            let start = self.sec_apps_scroll;
            for (vi, a) in self.sec_apps.iter().skip(start).take(APP_ROWS).enumerate() {
                let ai = start + vi;
                let r = self.sec_app_rect(vi);
                let selected = self.sec_apps_sel == ai;
                let hov = self.hover == SEC_APP0 + vi as u32;
                card(hdc, &r, if selected { SEL() } else if hov { CARD_HOVER() } else { CARD() }, LINE(), 0);
                if selected {
                    self.glow(&r, 8, GLOW(), 0.2);
                }
                let fg = if selected { SEL_TEXT() } else { INK() };
                let fg2 = if selected { SEL_SUB() } else { INK2() };
                let tr = rect(r.left + self.s(14), r.top + self.s(3), r.right - self.s(100), r.top + self.s(21));
                let sr = rect(r.left + self.s(14), r.top + self.s(20), r.right - self.s(100), r.bottom - self.s(2));
                let zr = rect(r.right - self.s(96), r.top, r.right - self.s(14), r.bottom);
                text(hdc, &a.name, &tr, f.body_b, fg, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
                let mut sub = a.publisher.clone();
                if !a.version.is_empty() {
                    if !sub.is_empty() {
                        sub += " · ";
                    }
                    sub += &a.version;
                }
                text(hdc, &sub, &sr, f.small, fg2, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
                let sz = if a.size_kb > 0 { security::human_size(a.size_kb) } else { "—".to_string() };
                text(hdc, &sz, &zr, f.body_b, fg, DT_RIGHT | DT_VCENTER | DT_SINGLELINE);
            }
            let has = self.sec_apps_sel < self.sec_apps.len();
            let un = if has { format!("Удалить «{}»", self.sec_apps[self.sec_apps_sel].name) } else { "Выбери программу выше".to_string() };
            self.action_btn(hdc, SEC_UNINSTALL, &self.sec_uninstall_rect(), &un, has);
            self.option(hdc, SEC_REFRESH, &self.sec_refresh_rect(), "Обновить список", false, f.small);
            let m: &str = if self.sec_msg.is_empty() {
                "Удаляет штатный деинсталлятор программы — как «Параметры → Приложения». Перед этим объясню, что будет."
            } else {
                &self.sec_msg
            };
            text(hdc, m, &self.row(590, 34), f.small, if self.sec_msg.is_empty() { INK3() } else { msg_col(m) }, DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);
        }
    }

    unsafe fn draw(&self, hdc: HDC, cw: i32) {
        let f = &self.fonts;
        let on = running();
        let hk = keys::name(SHARED.hotkey.load(Relaxed));
        let trig = SHARED.trigger.load(Relaxed);
        let lmb = trig == TRIGGER_LMB;

        let clean = self.side_hidden();
        if clean {
            // чистый полноэкранный режим, как у современных ИИ-интерфейсов: одна тонкая строка
            let my = self.s(HEADER / 2);
            let (mx, r0) = (self.s(M + 8), self.s(5));
            disc(hdc, mx, my, r0, ai_accent(), ai_accent());
            text(hdc, "ИИ-ПОМОЩНИК", &rect(self.s(M + 22), 0, self.s(220), self.s(HEADER - 4)), f.label, INK2(), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
        } else {
        // ----- шапка (прозрачная поверх холодного фона) = заголовок окна -----
            // фирменный знак: синяя «снежинка-звезда»
            {
                let (mx, my) = (self.s(M + 9), self.s(HEADER / 2));
                let r0 = self.s(6);
                disc(hdc, mx, my, r0, GLOW(), GLOW());
                let pen = CreatePen(PS_SOLID, self.s(1).max(1), GLOW());
                let op = SelectObject(hdc, pen);
                for k in 0..8 {
                    let a = k as f32 * std::f32::consts::FRAC_PI_4 + 0.4;
                    let (s0, s1) = ((r0 + self.s(3)) as f32, (r0 + self.s(7)) as f32);
                    let (x0, y0) = ((mx as f32 + a.cos() * s0) as i32, (my as f32 + a.sin() * s0) as i32);
                    let (x1, y1) = ((mx as f32 + a.cos() * s1) as i32, (my as f32 + a.sin() * s1) as i32);
                    MoveToEx(hdc, x0, y0, null_mut());
                    LineTo(hdc, x1, y1);
                }
                SelectObject(hdc, op);
                DeleteObject(pen);
            }
            text(hdc, "АВТОКЛИКЕР", &rect(self.s(M + 24), 0, self.s(M + 160), self.s(HEADER - 4)), f.label, INK2(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            let status_x = self.s(M + 170);
            if self.game.name.is_empty() {
                disc(hdc, status_x + self.s(5), self.s(HEADER / 2 - 2), self.s(4), INK3(), INK3());
                self.text_photo(hdc, "игра не запущена", &rect(status_x + self.s(16), 0, self.theme_rect().left - self.s(12), self.s(HEADER - 4)), f.sub, INK2(), DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
            } else {
                // индикатор запущенной игры
                disc(hdc, status_x + self.s(5), self.s(HEADER / 2 - 2), self.s(4), GREEN, rgb(25, 80, 40));
                let gname = if self.game.is_roblox() && self.rbx.in_game && !self.rbx.game_name.is_empty() {
                    format!("запущена игра: Roblox · {}", self.rbx.game_name)
                } else {
                    format!("запущена игра: {}", self.game.name)
                };
                let right = self.theme_rect().left - self.s(12);
                self.text_photo(
                    hdc,
                    &gname,
                    &rect(status_x + self.s(16), 0, right, self.s(HEADER - 4)),
                    f.sub,
                    INK(),
                    DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS,
                );
            }
        }
        // кнопки окна
        for i in 0..3 {
            let br = self.wbtn_rect(i);
            let hov = self.hover == WBTN0 + i as u32;
            if hov {
                fill(hdc, &br, if i == 2 { rgb(64, 90, 140) } else { CARD_HOVER() });
            }
            let fg = if hov && i == 2 { rgb(255, 255, 255) } else { INK() };
            let (cx, cy) = ((br.left + br.right) / 2, (br.top + br.bottom) / 2);
            let k = self.s(5);
            let t = self.s(1).max(1);
            match i {
                0 => fill(hdc, &rect(cx - k, cy, cx + k, cy + t), fg),
                1 => {
                    if IsZoomed(self.hwnd) != 0 {
                        frame(hdc, &rect(cx - k + self.s(2), cy - k, cx + k, cy + k - self.s(2)), fg, t);
                        fill(hdc, &rect(cx - k, cy - k + self.s(2), cx + k - self.s(2), cy + k), if hov { CARD_HOVER() } else { CARD() });
                        frame(hdc, &rect(cx - k, cy - k + self.s(2), cx + k - self.s(2), cy + k), fg, t);
                    } else {
                        frame(hdc, &rect(cx - k, cy - k, cx + k, cy + k), fg, t);
                    }
                }
                _ => {
                    for d in -k..=k {
                        fill(hdc, &rect(cx + d, cy + d, cx + d + t + 1, cy + d + t + 1), fg);
                        fill(hdc, &rect(cx + d, cy - d, cx + d + t + 1, cy - d + t + 1), fg);
                    }
                }
            }
        }
        if !clean {
        // штамп — это и кнопка вкл/выкл (большой пилл справа в шапке)
            let st = self.stamp_rect();
            let hov = self.hover == STAMP;
            let prs = self.pressed == STAMP;
            let (fill_c, edge, txt_c) = if on {
                if hov || prs { (RED_HOVER, RED_HOVER, rgb(248, 250, 255)) } else { (RED, RED_HOVER, rgb(248, 250, 255)) }
            } else if prs {
                (if dark() { rgb(24, 29, 39) } else { rgb(232, 238, 247) }, GREEN, GREEN)
            } else if hov {
                (CARD_HOVER(), GREEN, GREEN)
            } else {
                (CARD(), GREEN, GREEN)
            };
            card(hdc, &st, fill_c, edge, if prs { 0 } else { self.s(2) });
            if prs {
                self.prs_frame(hdc, &st);
            }
            text_caps(hdc, if on { "ВКЛ" } else { "ВЫКЛ" }, &st, f.stamp, txt_c, self.s(2));
            if on && !prs {
                self.glow(&st, 12, RED, 0.4);
            }

            // тонкая акцентная линия во всю ширину под шапкой (затухает к краям)
            {
                let y = self.s(HEADER - 2);
                let steps = 24;
                let seg = cw / steps;
                for i in 0..steps {
                    let t = (i as f32 + 0.5) / steps as f32; // 0..1 от левого к правому
                    let k = (1.0 - (t - 0.5).abs() * 2.0).powf(1.6); // колокол
                    let (br, bg, bb) = if dark() { (110, 156, 246) } else { (74, 122, 229) };
                    let dim = 0.22 + 0.78 * k;
                    let c = rgb((br as f32 * dim) as u8, (bg as f32 * dim) as u8, (bb as f32 * dim) as u8);
                    fill(hdc, &rect(i * seg, y, (i + 1) * seg + 1, y + 2), c);
                }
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
            self.icon_reqs.borrow_mut().push((icx, icy, if dk { "sun" } else { "moon" }, false, self.s(17)));
            let tt = rect(tr.left + self.s(32), tr.top, tr.right - self.s(6), tr.bottom);
            text(hdc, if dk { "Светлая" } else { "Тёмная" }, &tt, f.body_b, INK(), DT_LEFT | DT_VCENTER | DT_SINGLELINE);

            // «Настройки»: шестерёнка (рисуется — эмодзи GDI не умеет) и надпись
            {
                let sr = self.setbtn_rect();
                let on = self.tab == TAB_SET;
                let hv = self.hover == SETBTN;
                let bg = if on { SEL() } else if hv { CARD_HOVER() } else { CARD() };
                card(hdc, &sr, bg, if on { SEL() } else if hv { INK2() } else { LINE() }, self.s(2));
                let ink = if on { SEL_TEXT() } else { INK() };
                let (gx, gy) = (sr.left + self.s(17), (sr.top + sr.bottom) / 2);
                self.icon_reqs.borrow_mut().push((gx, gy, "gear", on, self.s(19)));
                let tt = rect(sr.left + self.s(32), sr.top, sr.right - self.s(6), sr.bottom);
                text(hdc, "Настройки", &tt, f.body_b, ink, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
            }
            // янтарная таблетка «↑»: на GitHub вышла версия посвежее — нажми, поставлю сама
            if update::available().is_some() {
                let br = self.upd_badge_rect();
                let hov = self.hover == SET_UPDATE;
                card(hdc, &br, if hov { rgb(234, 138, 24) } else { rgb(217, 119, 6) }, rgb(160, 84, 0), 0);
                self.glow(&br, 9, rgb(217, 119, 6), 0.3);
                let ar = rect(br.left, br.top, br.right, br.bottom);
                text(hdc, "↑", &ar, f.body_b, rgb(255, 255, 255), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            }
        }
        if !self.side_hidden() {
            self.draw_tabs(hdc);
        }
        match self.tab {
            TAB_SET => self.draw_settings(hdc),
            TAB_CLICKER => self.draw_clicker(hdc, &hk),
            TAB_ZOOM => self.draw_zoom(hdc),
            TAB_GFX if self.gfx_view == 1 => self.draw_tex_page(hdc),
            TAB_GFX if self.gfx_view == 2 => self.draw_ui_page(hdc),
            TAB_GFX => self.draw_gfx(hdc),
            TAB_BOOST => self.draw_boost(hdc),
            TAB_XHAIR => self.draw_xhair(hdc),
            TAB_ASST => self.draw_assistant(hdc),
            TAB_SMART => self.draw_smart(hdc),
            TAB_AI => self.draw_ai(hdc),
            TAB_REC => self.draw_rec(hdc),
            TAB_DISK => self.draw_disk(hdc),
            TAB_WPN => self.draw_weapons(hdc),
            TAB_SEC => self.draw_security(hdc),
            TAB_RBX => self.draw_rbx_page(hdc),
            _ => self.draw_where(hdc),
        }

        // свёрнутое меню: подпись под курсором у значка
        if self.side_compact {
            let hv = (0..TAB_NAMES.len()).find(|&i| !self.tab_hidden(i) && self.hover == Self::tab_id(i));
            let tip: Option<(RECT, String)> = if let Some(i) = hv {
                Some((self.tab_rect(i), format!("{} — {}", TAB_NAMES[i].0, TAB_NAMES[i].1)))
            } else if self.hover == SIDETAB {
                Some((self.side_collapse_rect(), "Развернуть меню".to_string()))
            } else if self.hover == RBXPROF {
                Some((self.side_game_rect(), "Профиль и игра Roblox".to_string()))
            } else {
                None
            };
            if let Some((r, t)) = tip {
                let w = text_width(hdc, &t, f.body_b) + self.s(28);
                let h = self.s(32);
                let x = r.right + self.s(10);
                let y = (r.top + r.bottom) / 2 - h / 2;
                let tr = rect(x, y, x + w, y + h);
                card(hdc, &tr, SEL(), SEL(), 0);
                self.glow(&tr, 10, GLOW(), 0.35);
                text(hdc, &t, &tr, f.body_b, SEL_TEXT(), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            }
        }

        if !clean {
        // ----- подвал -----
            let ly = self.s(self.lh - 40);
            fill(hdc, &rect(self.s(M), ly, cw - self.s(M), ly + 1), LINE());
            let fy = self.s(self.lh - 36);
            let fh = self.s(26);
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
            } else if keyclick::ON.load(Relaxed) && self.kb.iter().any(|b| b.vk != 0) {
                match keyclick::ACTIVE.load(Relaxed) {
                    0 => "Выключено · клики на клавишах готовы".to_string(),
                    vk => format!("Клики на клавишах · работает {}", keys::name(vk)),
                }
            } else {
                "Выключено".to_string()
            };
            let sr2 = rect(self.s(M) + self.s(20), fy, cw - self.s(M) - self.s(80), fy + fh);
            text(hdc, &status, &sr2, f.body_b, INK(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            let vr = rect(cw - self.s(M) - self.s(80), fy, cw - self.s(M), fy + fh);
            self.text_photo(hdc, &format!("v{VERSION}"), &vr, f.small, INK2(), DT_RIGHT | DT_VCENTER | DT_SINGLELINE);
        }
    }
}

/// Поставить заново шрифт и цвет значков, если Roblox обновился (новая папка версии без них).
fn reapply_ui(font: &str, tint: &str) {
    if !font.is_empty() && rbxui::font_missing() {
        let _ = rbxui::apply_font(font);
    }
    if !tint.is_empty() && rbxui::tint_missing() {
        let _ = rbxui::apply_tint(tint);
    }
}

/// Поставить заново свои текстуры, которые Roblox сбросил обновлением.
fn reapply_tex(tex: &[(String, String)]) {
    for (m, src) in tex {
        if rbxtex::known(m) && rbxtex::missing(m) {
            let _ = rbxtex::apply_src(m, src);
        }
    }
}

// ---------------- оконная процедура ----------------

/// Размер окна по размеру содержимого: рамки слева, справа и снизу — как у Windows, а заголовка нет
/// (его заменяет своя шапка программы).
unsafe fn adjust_rect(r: &mut RECT, dpi: u32) {
    let top = r.top;
    AdjustWindowRectExForDpi(r, WIN_STYLE, 0, 0, dpi);
    r.top = top;
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // WebView2 создаётся лениво, внутри вложенного опроса COM-сообщений:
    // в это время наши обработчики не вызываем (кроме закрытия окна)
    if webview2::in_init() && msg != WM_CLOSE && msg != WM_DESTROY && msg != WM_QUIT {
        return DefWindowProcW(hwnd, msg, wp, lp);
    }
    if msg == WM_NCCALCSIZE && wp != 0 {
        // убираем заголовок Windows: верх окна — сразу наша шапка, остальные рамки (растягивание) — как были
        let p = &mut *(lp as *mut NCCALCSIZE_PARAMS);
        let top = p.rgrc[0].top;
        DefWindowProcW(hwnd, msg, wp, lp);
        p.rgrc[0].top = top;
        if IsZoomed(hwnd) != 0 {
            // развёрнутое окно Windows сдвигает за край экрана на толщину рамки
            let dpi = GetDpiForWindow(hwnd).max(96);
            p.rgrc[0].top += GetSystemMetricsForDpi(SM_CYFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
        }
        return 0;
    }
    if msg == WM_NCHITTEST {
        let hit = DefWindowProcW(hwnd, msg, wp, lp);
        if hit != HTCLIENT as isize {
            return hit;
        }
        let mut pt = POINT { x: (lp & 0xFFFF) as u16 as i16 as i32, y: ((lp >> 16) & 0xFFFF) as u16 as i16 as i32 };
        ScreenToClient(hwnd, &mut pt);
        if let Some(a) = app() {
            let zoomed = IsZoomed(hwnd) != 0;
            let edge = a.s(6);
            if !zoomed && pt.y < edge {
                let mut cr: RECT = std::mem::zeroed();
                GetClientRect(hwnd, &mut cr);
                return if pt.x < edge * 2 {
                    HTTOPLEFT as isize
                } else if pt.x > cr.right - edge * 2 {
                    HTTOPRIGHT as isize
                } else {
                    HTTOP as isize
                };
            }
            if pt.y < a.s(HEADER) {
                let over = a.items().iter().any(|(_, r)| pt.x >= r.left && pt.x < r.right && pt.y >= r.top && pt.y < r.bottom);
                if !over {
                    return HTCAPTION as isize;
                }
            }
        }
        return HTCLIENT as isize;
    }
    if msg == WM_GETMINMAXINFO {
        // окно можно растягивать, но не меньше, чем влезает всё содержимое
        let dpi = GetDpiForWindow(hwnd).max(96);
        let sc = dpi as f32 / 96.0;
        let mut r = rect(0, 0, (MIN_W as f32 * sc).round() as i32, (MIN_H as f32 * sc).round() as i32);
        adjust_rect(&mut r, dpi);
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
                if a.sizemove.get() {
                    a.sized.set(true);
                }
                a.update_size();
                // превью подстраивается под новый размер окна сразу
                if a.tab == TAB_AI && a.side_hidden() {
                    let p = a.ai_prev_body();
                    webview2::resize_now([p.left, p.top, p.right, p.bottom]);
                }
            }
            0
        }
        WM_ENTERSIZEMOVE => {
            a.sizemove.set(true);
            a.sized.set(false);
            0
        }
        WM_EXITSIZEMOVE => {
            let sized = a.sized.get();
            a.sizemove.set(false);
            a.sized.set(false);
            if sized {
                // отпустил край — всё точно под новый размер (бумага, плеер)
                a.rebuild();
            } else if a.deferred.get() {
                a.invalidate();
            }
            a.deferred.set(false);
            0
        }
        rec::WM_APP_REC => {
            a.on_rec_events();
            a.invalidate();
            0
        }
        player::WM_APP_PLAYER => {
            a.on_player();
            0
        }
        clipedit::WM_APP_EDIT => {
            a.on_edit_replies();
            a.invalidate();
            0
        }
        WM_HOTKEY => {
            if a.capturing {
                return 0; // выбираем клавишу — не срабатываем
            }
            match wp as i32 {
                HK_REC => a.rec_toggle(true),
                HK_SHOT => a.rec_shot(true),
                HK_REPLAY => a.replay_save_now(),
                _ => {}
            }
            a.invalidate();
            0
        }
        WM_LBUTTONUP => {
            if a.pressed != 0 {
                a.pressed = 0;
                a.invalidate();
            }
            if a.ed_drag {
                a.ed_drag = false;
                ReleaseCapture();
                a.ed_drag_to(x_of(lp));
                a.ed_grab = 0;
            }
            if a.ai_split_drag {
                a.ai_split_drag = false;
                ReleaseCapture();
                a.invalidate();
            }
            0
        }
        WM_APP_UPDATE => {
            if wp == 1 {
                // установщик скачан и запущен — тихо ставим и закрываем окно (новая версия откроется сама)
                a.save();
                unsafe {
                    DestroyWindow(a.hwnd);
                }
                return 0;
            }
            a.invalidate();
            0
        }
        WM_APP_SCAN => {
            if wp == 2 {
                if let Some(((title, where_), r)) = FIX_RES.lock().ok().and_then(|mut g| g.take()) {
                    a.sec_msg = match r {
                        Ok(0) => {
                            a.sec_threats.retain(|t| !(t.title == title && t.where_ == where_));
                            format!("✓ Исправлено: {title}")
                        }
                        Ok(c) => format!("Не вышло исправить (код {c}). Попробуй ещё раз или проверь антивирусом."),
                        Err(e) => format!("Не исправлено: {e}"),
                    };
                }
            } else if wp == 1 {
                let r = DEFENDER_RES.lock().ok().and_then(|mut g| g.take());
                a.sec_msg = match r {
                    Some(Ok(false)) => "✓ Защитник Windows проверил — угроз нет.".into(),
                    Some(Ok(true)) => "⚠ Защитник Windows нашёл угрозы — открой «Безопасность Windows → Журнал защиты».".into(),
                    Some(Err(e)) => format!("Не получилось проверить Защитником: {e}"),
                    None => String::new(),
                };
            } else {
                if let Some(v) = SCAN_RES.lock().ok().and_then(|mut g| g.take()) {
                    a.sec_threats = v;
                }
                a.sec_scanning = false;
                a.sec_scanned = true;
                a.sec_stats = security::scan_stats().into_iter().map(|(n, c)| format!("{c} {n}")).collect();
                a.sec_elapsed = security::SCAN_ELAPSED_MS.load(Relaxed);
                let high = a.sec_threats.iter().filter(|t| t.high).count();
                a.sec_msg = if a.sec_threats.is_empty() {
                    String::new()
                } else {
                    format!("Нашёл: {} · опасных: {high}. Убирай — всё попадает в карантин и возвращается одной кнопкой.", a.sec_threats.len())
                };
                trace(&format!("безопасность: найдено {} (опасных {high})", a.sec_threats.len()));
                a.sec_quarantine_n = security::quarantine_count();
            }
            a.invalidate();
            0
        }
        WM_APP_WEAPONS => {
            a.hud.update(a.scale);
            if a.tab == TAB_WPN {
                a.invalidate();
            }
            0
        }
        WM_APP_UI => {
            a.on_ui_done();
            a.invalidate();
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
        rbxinfo::WM_APP_RBXINFO => {
            a.on_rbxinfo();
            0
        }
        ai::WM_APP_AI => {
            a.on_ai();
            0
        }
        WM_MOUSEWHEEL => {
            if a.tab == TAB_AI {
                let d = (hi(wp) as u16 as i16) as i32;
                if a.side_hidden() {
                    let mut pt = POINT { x: 0, y: 0 };
                    GetCursorPos(&mut pt);
                    ScreenToClient(hwnd, &mut pt);
                    if contains(&a.ai_prev_rect(), pt.x, pt.y) {
                        a.ai_code_scroll = (a.ai_code_scroll + d * a.s(48) / 120).clamp(0, a.ai_code_max.get());
                        a.invalidate();
                        return 0;
                    }
                }
                a.ai_scroll = (a.ai_scroll + d * a.s(48) / 120).clamp(0, a.ai_max.get());
                a.invalidate();
            } else if a.tab == TAB_REC && a.rec_view == 0 {
                let d = (hi(wp) as u16 as i16) as i32;
                let step = (d.unsigned_abs().max(1) + 119) / 120;
                let step = (step as usize).max(1);
                let max = a.rec_files.len().saturating_sub(a.rec_n());
                a.rec_scroll = if d > 0 { a.rec_scroll.saturating_sub(step) } else { (a.rec_scroll + step).min(max) };
                a.invalidate();
            }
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
            if a.ed_drag {
                a.ed_drag_to(x_of(lp));
            }
            if a.ai_split_drag {
                // позиция внутри контента (логические единицы, до масштаба и dx-сдвига)
                let xl = x_of(lp) as f32 / a.scale - a.dx() as f32;
                let full = a.cw() as f32;
                let chat_w = (xl - CX as f32 - 4.0).max(420.0);
                a.ai_split = (1.0 - chat_w / (full - 10.0)).clamp(0.28, 0.72);
                // перетаскиваем нативный EDIT вместе с полем ввода, чтобы он не отставал от отрисовки
                a.place_ai_edit_fast();
                // превью подстраивается ПОД МЫШЬ, а не на следующем тике таймера
                let p = a.ai_prev_body();
                webview2::resize_now([p.left, p.top, p.right, p.bottom]);
                a.invalidate();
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
            if lo(lp as usize) == HTCLIENT && a.hover == AI_SPLIT && (wp as HWND) == hwnd {
                SetCursor(a.sizewe);
                return 1;
            }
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
            if a.capturing && id != KEYBOX && !(REC_HK0..=REC_HK0 + 1).contains(&id) && !(KB_KEY0..=KB_KEY_END).contains(&id) && id != KB_TRIG0 + 2 {
                a.stop_capture();
            }
            if id == AI_SPLIT {
                a.ai_split_drag = true;
                a.pressed = AI_SPLIT;
                SetCapture(hwnd);
                a.invalidate();
                return 0;
            }
            if id == ED_BAR {
                a.ed_drag = true;
                a.ed_grab = a.ed_handle_at(x_of(lp));
                SetCapture(hwnd);
                a.ed_drag_to(x_of(lp));
            }
            a.pressed = id;
            if id != 0 {
                a.on_click(id);
            }
            a.invalidate();
            0
        }
        WM_COMMAND => {
            if lo(wp) as usize == ID_AI_KEY && hi(wp) == EN_CHANGE {
                a.on_key_edit();
                return 0;
            }
            let cid = lo(wp) as usize;
            if (ID_KB0..ID_KB0 + keyclick::MAX).contains(&cid) {
                let i = cid - ID_KB0;
                let code = hi(wp);
                if code == EN_CHANGE {
                    let mut buf = [0u16; 16];
                    let n = GetWindowTextW(a.kb_edits[i], buf.as_mut_ptr(), buf.len() as i32);
                    let s = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
                    if let Ok(v) = s.trim().parse::<u32>() {
                        let v = v.min(MAX_INTERVAL);
                        if v >= 1 && i < a.kb.len() && a.kb[i].ms != v {
                            a.kb[i].ms = v;
                            a.kb_msg.clear();
                            a.kb_apply(false);
                            a.invalidate();
                        }
                    }
                } else if code == EN_KILLFOCUS {
                    a.kb_fill();
                }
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
                TIMER_FADE => a.fade_tick(),
                TIMER_SCALE => a.scale_tick(),
                TIMER_PGF => a.invalidate(),
                TIMER_SPACE => {
                    if a.tab == TAB_AI {
                        a.invalidate();
                    }
                }
                TIMER_ASST => a.update_assistant(),
                TIMER_UI => {
                    a.ticks = a.ticks.wrapping_add(1);
                    // живое веб-превью ответа ИИ (WebView2) — только в чистом полноэкранном режиме
                    if a.side_hidden() {
                        let p = a.ai_prev_body();
                        let body = [p.left, p.top, p.right, p.bottom];
                        let doc = a.ai_web_document();
                        webview2::sync(hwnd as isize, Some(body), doc.as_deref());
                        if webview2::last_error().is_some() && !WEBVIEW2_NOTE.swap(true, Relaxed) {
                            if let Some(e) = webview2::last_error() {
                                ai::push(ai::Role::Note, format!("⚠ Живое превью не запустилось (WebView2): {e}. Показываю код как раньше."));
                            }
                        }
                    } else {
                        webview2::hide();
                    }
                    // круг оружия: показывать, только когда игра на переднем плане; раз в секунду — снова поверх всех
                    if weapons::ENABLED.load(Relaxed) || a.hud.hwnd_shown() {
                        let was = weapons::GAME_ACTIVE.load(Relaxed);
                        weapons::tick();
                        if was != weapons::GAME_ACTIVE.load(Relaxed) || a.ticks % 10 == 0 {
                            a.hud.update(a.scale);
                        }
                    }
                    overlay::tick(a.rec_ovl(), rec::elapsed().unwrap_or(0), a.ticks);
                    a.fps_test_tick();
                    // монтаж: живые кадры, этапы и секундомер — перерисовываем так же часто, как во время размышления
                    if a.tab == TAB_AI && a.ai_view == 0 && (montage::busy() || montage::live_visible()) && a.ticks % 2 == 0 {
                        a.invalidate();
                    }
                    // ИИ занят: живой таймлайн шагов и секундомер — перерисовываем
                    if a.tab == TAB_AI && ai::BUSY.load(Relaxed) && a.ticks % 2 == 0 {
                        a.invalidate();
                    }
                    // клики на клавишах: перерисовать, когда клавиша зажата / отпущена (и счётчик на их странице)
                    let kb_now = (
                        keyclick::ACTIVE.load(Relaxed) | if keyclick::chat_open() { 0x100 } else { 0 },
                        if a.tab == TAB_CLICKER && a.click_view == 1 { keyclick::CLICKS.load(Relaxed) / 5 } else { 0 },
                    );
                    if kb_now != a.kb_seen {
                        a.kb_seen = kb_now;
                        a.invalidate();
                    }
                    // AFK: идёт обратный отсчёт и старт кликов — перерисовываем чаще, чем раз в секунду
                    if a.tab == TAB_CLICKER && (SHARED.running.load(Relaxed) || macrorec::recording() || macrorec::playing()) && a.ticks % 2 == 0 {
                        a.invalidate();
                    }
                    // запись: окно игры закрылось — сохраняем; время записи на кнопке — раз в секунду
                    if rec::recording() {
                        rec::poll();
                        if a.ticks % 10 == 0 && a.tab == TAB_REC {
                            a.invalidate();
                        }
                    }
                    // «Повтор»: держим последние секунды окна игры (и сколько накопилось — раз в секунду)
                    a.replay_tick();
                    if (rec::replay_running() || rec::replay_saving()) && a.ticks % (if rec::replay_saving() { 2 } else { 10 }) == 0 && a.tab == TAB_REC {
                        a.invalidate();
                    }
                    // «Безопасность»: пока идёт проверка — перерисовываем живой прогресс
                    if a.sec_scanning && a.tab == TAB_SEC && a.ticks % 5 == 0 {
                        a.invalidate();
                    }
                    // «Место на диске»: замер, очистка и перенос идут в фоне
                    let dg = disk::GEN.load(Relaxed);
                    if dg != a.dsk_gen {
                        a.dsk_gen = dg;
                        if a.tab == TAB_DISK || (a.tab == TAB_REC && a.rec_view == 3) {
                            a.invalidate();
                        }
                    }
                    if let Some(m) = disk::take_clean() {
                        a.dsk_msg = m;
                        a.invalidate();
                    }
                    if let Some(r) = disk::take_move() {
                        let msg = match r {
                            Ok(m) => {
                                if m.rec {
                                    a.apply_rec_dir(&m.dst);
                                }
                                if m.kf == Some(disk::KF_VIDEOS) {
                                    a.rec_refresh(false);
                                }
                                let left = if m.skipped > 0 {
                                    format!(" {} файл(ов) заняты другими программами — остались на старом месте.", m.skipped)
                                } else {
                                    String::new()
                                };
                                format!("✓ «{}»: перенёс {} в {}.{left}", m.what, disk::size_text(m.moved), m.dst.display())
                            }
                            Err(e) => format!("Не перенёс: {e}"),
                        };
                        a.dsk_msg = msg.clone();
                        a.rec_msg = msg;
                        a.save();
                        a.invalidate();
                    }
                    if disk::move_busy() && a.ticks % 5 == 0 && (a.tab == TAB_DISK || a.tab == TAB_REC) {
                        a.invalidate();
                    }
                    if a.tab == TAB_DISK && a.ticks % 30 == 15 && !disk::scan_busy() {
                        disk::refresh_drives();
                        a.invalidate();
                    }
                    // место кончается прямо во время записи — останавливаем, пока ролик ещё можно дописать
                    if rec::recording() && a.ticks % 20 == 5 {
                        let od = rec::out_dir();
                        if let Some((free, _)) = disk::free_space(&od) {
                            if free < 300 * 1_048_576 {
                                rec::stop();
                                overlay::rec_stop();
                                let l = disk::drive_of(&od).unwrap_or('C');
                                overlay::note(a.rec_win, &format!("Место на диске {l}: кончается — запись остановлена"), 4.0);
                                a.rec_msg = format!(
                                    "Место на диске {l}: почти кончилось — остановил запись, чтобы ролик сохранился. Почисти диск \
                                     во вкладке «Место на диске» или выбери для записей другой диск."
                                );
                                trace(&format!("rec: мало места ({free} байт) — стоп"));
                                a.invalidate();
                            }
                        }
                    }
                    // копия 9:16 для TikTok / Shorts
                    if let Some(r) = share::take_vertical() {
                        a.sh_msg = match r {
                            Ok(p) => {
                                a.rec_refresh(false);
                                let n = p.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
                                a.sh_path = Some(p);
                                format!("✓ Готова копия 9:16: {n}. Теперь выбери TikTok или YouTube (будет Shorts).")
                            }
                            Err(e) => format!("Не вышло: {e}"),
                        };
                        a.invalidate();
                    } else if share::vertical_busy() && a.ticks % 5 == 0 && a.tab == TAB_REC {
                        a.invalidate();
                    }
                    // сам перезапускаю Roblox после смены его файлов (ждём, пока допишутся)
                    if a.auto_rs != 0 {
                        if a.ticks >= a.auto_rs {
                            if a.tex_busy || a.ui_busy {
                                a.auto_rs = a.ticks + 10;
                            } else {
                                a.auto_rs = 0;
                                a.restart_armed = a.ticks + 5;
                                a.on_restart();
                            }
                            a.invalidate();
                        } else if (a.auto_rs - a.ticks) % 10 == 0 {
                            a.invalidate();
                        }
                    }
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
                    if a.ticks % 20 == 11 && a.tab == TAB_GFX && a.gfx_view >= 1 {
                        let st = rbxtex::stale_in_running();
                        if st != a.tex_stale {
                            a.tex_stale = st;
                            a.invalidate();
                        }
                    }
                    a.update_xhair();
                    if a.ticks % 10 == 5 {
                        a.xhair.keep_on_top();
                        a.assistant.keep_on_top();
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
            // AFK: включился (F6 или кнопка) — взводим паузу «начать через N с» и «экран не гаснет»; выключился — отпускаем
            let run = SHARED.running.load(Relaxed);
            if run != a.afk_run_seen {
                a.afk_run_seen = run;
                if run {
                    let delay = a.settings.x("afk_delay").parse::<u32>().unwrap_or(0).min(36_000);
                    clicker::arm(delay);
                    if a.settings.x("afk_screen") != "0" {
                        clicker::keep_awake(true);
                    }
                } else {
                    clicker::disarm();
                    macrorec::stop_play();
                    if macrorec::recording() {
                        macrorec::stop_record();
                        let s = macrorec::to_setting();
                        a.settings.set_x("macro", &s);
                        a.save();
                    }
                }
            }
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
            // идёт запись — дописываем файл, иначе MP4 не откроется
            if rec::recording() {
                rec::stop();
            }
            overlay::rec_stop();
            player::send(player::Cmd::Close);
            let t0 = std::time::Instant::now();
            while rec::finishing() && t0.elapsed() < std::time::Duration::from_secs(8) {
                std::thread::sleep(std::time::Duration::from_millis(30));
            }
            a.boost.restore_all();
            a.zoom.hide();
            a.zoom.set_color(None);
            SHARED.running.store(false, Relaxed);
            SHARED.quit.store(true, Relaxed);
            clicker::keep_awake_off();
            macrorec::stop_play();
            if macrorec::recording() {
                macrorec::stop_record();
                let s = macrorec::to_setting();
                a.settings.set_x("macro", &s);
                a.save();
            }
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

/// Открыть Crossroads в том Roblox, где стоят наши файлы. Сначала — Xbox-версия, если её файлы
/// поменялись (её запускает только Windows по ссылке), иначе — обычный Roblox напрямую из его папки.
fn launch_test_place() {
    let roots = rbxtex::roots();
    let xbox_ok = roots.iter().any(|r| game::is_xbox(r) && rbxtex::has_ours(r));
    if !xbox_ok {
        if let Some(exe) = game::installed_exe() {
            if std::process::Command::new(&exe).arg(TEST_PLACE).spawn().is_ok() {
                return;
            }
        }
    }
    open_url(TEST_PLACE);
}

/// Открыть ссылку в браузере по умолчанию.
/// Открыть Проводник на папке файла и выделить сам файл.
fn show_in_folder(p: &std::path::Path) {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    let op = wide("open");
    let exe = wide("explorer.exe");
    if p.exists() {
        let args = wide(&format!("/select,\"{}\"", p.display()));
        unsafe {
            ShellExecuteW(null_mut(), op.as_ptr(), exe.as_ptr(), args.as_ptr(), null_mut(), SW_SHOWNORMAL);
        }
    } else if let Some(d) = p.parent() {
        open_url(&d.to_string_lossy());
    }
}

/// Значок папки (рисуется линиями — цветные эмодзи GDI не умеет), по центру `r`.
/// Послать игре Shift+F6 — штатный переключатель внутриигрового интерфейса Roblox (HUD).
/// Вызывающий обязан заглушить свой F6 на время (clicker::hotkey_mute).
/// Если игру не удаётся вынести на передний план — клавиши не шлём вообще (иначе они попадут не в ту программу).
unsafe fn hud_toggle_game(game: isize) {
    if game == 0 || IsWindow(game as HWND) == 0 {
        return;
    }
    if SetForegroundWindow(game as HWND) == 0 {
        return;
    }
    std::thread::sleep(std::time::Duration::from_millis(140));
    if GetForegroundWindow() != game as HWND {
        return;
    }
    let send = |vk: u32, up: bool| {
        let sc = MapVirtualKeyW(vk, MAPVK_VK_TO_VSC) as u16;
        let mut i: INPUT = std::mem::zeroed();
        i.r#type = INPUT_KEYBOARD;
        i.Anonymous.ki.wVk = vk as u16;
        i.Anonymous.ki.wScan = sc;
        let mut f = if up { KEYEVENTF_KEYUP } else { 0 };
        if sc != 0 {
            f |= KEYEVENTF_SCANCODE;
        }
        i.Anonymous.ki.dwFlags = f;
        i.Anonymous.ki.dwExtraInfo = clicker::MAGIC; // свои же хуки это событие пропускают
        SendInput(1, &i, std::mem::size_of::<INPUT>() as i32);
    };
    send(0xA0, false); // левый Shift
    send(0x75, false); // F6
    send(0x75, true);
    send(0xA0, true);
}

unsafe fn folder_icon(hdc: HDC, r: &RECT, c: u32, scale: f32) {
    let s = |v: f32| (v * scale).round() as i32;
    let (w, h) = (s(18.0), s(13.0));
    let x = (r.left + r.right - w) / 2;
    let y = (r.top + r.bottom - h) / 2;
    let t = s(1.6).max(1);
    // ушко
    fill(hdc, &rect(x, y, x + s(7.0), y + s(3.0)), c);
    // рамка корпуса
    fill(hdc, &rect(x, y + s(2.0), x + w, y + s(2.0) + t), c);
    fill(hdc, &rect(x, y + h - t, x + w, y + h), c);
    fill(hdc, &rect(x, y + s(2.0), x + t, y + h), c);
    fill(hdc, &rect(x + w - t, y + s(2.0), x + w, y + h), c);
    // клапан
    fill(hdc, &rect(x, y + s(5.0), x + w, y + s(5.0) + t), c);
}

/// Открыть URL/файл в системном браузере. false — Windows отказала (нет браузера, файла и т.п.).
fn open_url(url: &str) -> bool {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    let op = wide("open");
    let u = wide(url);
    unsafe {
        let h = ShellExecuteW(null_mut(), op.as_ptr(), u.as_ptr(), null_mut(), null_mut(), SW_SHOWNORMAL);
        h as isize > 32
    }
}

/// Windows 11: тёмный/светлый заголовок в тон холодного фона и скруглённые углы рамки.
unsafe fn set_caption_colors(hwnd: HWND) {
    let (kr, kg, kb) = kraft();
    let cap = rgb(kr, kg, kb);
    let txt = INK();
    let dark_mode: i32 = dark() as i32;
    // окно тянется — углы остаются аккуратными (Win11)
    let round: u32 = 2; // DWMWCP_ROUND
    DwmSetWindowAttribute(hwnd, 33, &round as *const u32 as _, 4);
    DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE as u32, &dark_mode as *const i32 as _, 4);
    DwmSetWindowAttribute(hwnd, DWMWA_CAPTION_COLOR as u32, &cap as *const u32 as _, 4);
    DwmSetWindowAttribute(hwnd, DWMWA_TEXT_COLOR as u32, &txt as *const u32 as _, 4);
    DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR as u32, &cap as *const u32 as _, 4);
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
    if args.len() >= 4 && args[1] == "--montage-test" {
        montage::self_test(&args[2], &args[3]);
        return;
    }
    // проверка в CI: «Водяной знак» самопроверяется на программной видеокарте (WARP)
    if args.len() >= 3 && args[1] == "--wm-test" {
        match windows_capture::watermark::self_test(std::path::Path::new(&args[2])) {
            Ok(msg) => {
                let _ = std::fs::write(format!("{}.txt", &args[2]), format!("OK {msg}"));
            }
            Err(e) => {
                let _ = std::fs::write(format!("{}.txt", &args[2]), format!("FAIL {e}"));
                std::process::exit(1);
            }
        }
        return;
    }
    if args.len() >= 3 && args[1] == "--ai-test" {
        ai::self_test(&args[2]);
        return;
    }
    // проверки в CI: распознавание голоса, интернет для ИИ, музыка для монтажа
    if args.len() >= 4 && args[1] == "--voice-test" {
        voice::self_test(&args[2], &args[3]);
        return;
    }
    if args.len() >= 3 && args[1] == "--web-test" {
        web::self_test(&args[2]);
        return;
    }
    if args.len() >= 3 && args[1] == "--webview-test" {
        webview2::self_test(&args[2]);
        return;
    }
    if args.len() >= 4 && args[1] == "--music-test" {
        let r = music::render(music::style_of(&args[2]), 12.0, std::path::Path::new(&args[3]));
        let _ = std::fs::write(format!("{}.txt", args[3]), format!("{r:?}"));
        return;
    }
    // проверка в CI: AutoClicker.exe --replay-test "Заголовок окна" 15 out.txt — «Повтор» последних 15 с
    if args.len() >= 5 && args[1] == "--replay-test" {
        let h = unsafe { FindWindowW(null_mut(), wide(&args[2]).as_ptr()) } as isize;
        let res = rec::replay_self_test(h, args[3].parse().unwrap_or(15));
        let _ = std::fs::write(&args[4], res);
        return;
    }
    // проверка в CI: AutoClicker.exe --fps-test "Заголовок окна" out.txt — сколько кадров в секунду показывает окно
    if args.len() >= 4 && args[1] == "--fps-test" {
        let h = unsafe { FindWindowW(null_mut(), wide(&args[2]).as_ptr()) };
        let res = match fpsmeter::start(h as isize) {
            Ok(m) => {
                std::thread::sleep(std::time::Duration::from_millis(800));
                let (f0, t0) = (fpsmeter::frames(), std::time::Instant::now());
                std::thread::sleep(std::time::Duration::from_secs(4));
                let fps = (fpsmeter::frames() - f0) as f32 / t0.elapsed().as_secs_f32();
                m.stop();
                format!("OK {fps:.1} FPS")
            }
            Err(e) => format!("ERR {e}"),
        };
        let _ = std::fs::write(&args[3], res);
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
        // записи на другом диске (выбрано в «Настройках записи»)
        if !settings.x("rec_dir").is_empty() {
            rec::set_out_dir(Some(PathBuf::from(settings.x("rec_dir"))));
        }
        // водяной знак: включён по умолчанию — выставим с первой же игрой
        // (rbxinfo пришлёт игру → on_rbxinfo вызовет wm_sync)

        let icon_big = LoadImageW(hinst, 1 as _, IMAGE_ICON, 0, 0, LR_DEFAULTSIZE) as HICON;
        let icon_small = LoadImageW(hinst, 1 as _, IMAGE_ICON, 16, 16, 0) as HICON;
        let arrow = LoadCursorW(null_mut(), IDC_ARROW);
        let hand = LoadCursorW(null_mut(), IDC_HAND);
        let sizewe = LoadCursorW(null_mut(), IDC_SIZEWE);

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
            WS_EX_LAYERED, // только на время плавного появления (потом снимается)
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
        adjust_rect(&mut wr, dpi);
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
        SetWindowPos(hwnd, null_mut(), x, y, ww, wh, SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);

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
        let kb_edits: [HWND; keyclick::MAX] = std::array::from_fn(|i| {
            let e = CreateWindowExW(
                0,
                edit_cls.as_ptr(),
                null_mut(),
                WS_CHILD | ES_NUMBER as u32 | ES_AUTOHSCROLL as u32,
                0,
                0,
                10,
                10,
                hwnd,
                (ID_KB0 + i) as _,
                hinst,
                null_mut(),
            );
            SendMessageW(e, EM_LIMITTEXT, 6, 0);
            e
        });
        let kcue = wide("нажми сюда и Ctrl+V — вставь ключ");
        SendMessageW(ai_key_edit, 0x1501 /* EM_SETCUEBANNER */, 1, kcue.as_ptr() as isize);

        // «kb2» — с режимом «Клавиша» (повтор); старый список «kb» (только клики мышью) переводим в повтор
        let kb_list = if settings.x("kb2").is_empty() {
            let mut v = keyclick::parse(settings.x("kb"));
            for b in v.iter_mut().filter(|b| !keyclick::is_mouse(b.vk)) {
                b.button = keyclick::KEY;
            }
            v
        } else {
            keyclick::parse(settings.x("kb2"))
        };
        let side_compact0 = settings.xon("side_compact");
        let boxed = Box::new(App {
            hwnd,
            edit,
            scale,
            fonts: Fonts::new(scale),
            edit_brush: CreateSolidBrush(CARD()),
            texture: Vec::new(),
            tex_size: (0, 0),
            bg_space: false,
            space_fx: space::Space::new(),
            back_bmp: null_mut(),
            back_bits: null_mut(),
            back_size: (0, 0),
            sizemove: Cell::new(false),
            sized: Cell::new(false),
            deferred: Cell::new(false),
            scale_anim: None,
            page_fade: None,
            last_tab: 255,
            dpi_seen: 0.0,
            ai_layout: RefCell::new((0, Vec::new(), 0)),
            ai_code_open: std::cell::RefCell::new(std::collections::HashSet::new()),
            ai_code_stamp: Cell::new(0),
            code_hits: RefCell::new(Vec::new()),
            lw: W0,
            lh: H0,
            hover: 0,
            tracking: false,
            capturing: false,
            picking: false,
            cap_prev: [false; 256],
            tab: TAB_CLICKER,
            rec_view: 0,
            dsk_sel: {
                let v: Vec<bool> = settings.x("dsk_sel").chars().map(|c| c == '1').collect();
                if v.len() == 10 { std::array::from_fn(|i| v[i]) } else { disk::CAT_DEFAULT }
            },
            dsk_msg: String::new(),
            dsk_confirm: None,
            dsk_gen: 0,
            rec_msg: String::new(),
            wm_game: None,
            rec_files: Vec::new(),
            rec_scroll: 0,
            fps_test: None,
            fps_watch: None,
            fps_hot_until: None,
            fps_watch_retry: 0,
            fps_drops: 0,
            rec_hk_fail: false,
            rec_sel: Vec::new(),
            rec_joining: false,
            mt_files: Vec::new(),
            rec_win: 0,
            cap_hud: 0,
            cap_target: 0,
            rpl_hk_fail: false,
            sh_path: None,
            sh_msg: String::new(),
            set_prev: TAB_CLICKER,
            boot: std::time::Instant::now(),
            splash: Vec::new(),
            ed_path: None,
            ed_dur: 0,
            ed_pos: 0,
            ed_a: 0,
            ed_b: 0,
            ed_cut: false,
            ed_img: None,
            ed_busy: false,
            ed_drag: false,
            ed_grab: 0,
            ed_full: std::time::Instant::now(),
            ed_msg: String::new(),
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
            upd_armed: 0,
            pressed: 0,
            ai_full: false,
            ai_split: 0.40,
            ai_split_drag: false,
            ai_code_scroll: 0,
            ai_code_max: Cell::new(0),
            auto_rs: 0,
            restart_msg: String::new(),
            msg_until: 0,
            ticks: 0,
            hand,
            arrow,
            sizewe,
            rbx: rbxinfo::Info::default(),
            avatar_px: None,
            icon_px: None,
            glows: RefCell::new(Vec::new()),
            icon_reqs: std::cell::RefCell::new(Vec::new()),
            chat_imgs: std::cell::RefCell::new(Vec::new()),
            assistant: assistant::Assistant::new(hinst),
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
            click_view: 0,
            afk_run_seen: false,
            kb: kb_list,
            kb_edits,
            kb_msg: String::new(),
            kb_seen: (0, 0),
            side_compact: side_compact0,
            hud: weapons::Hud::new(hinst),
            wg_icons: RefCell::new(Vec::new()),
            wg_prev: RefCell::new(None),
            asst_prev: RefCell::new(None),
            ai_bubble_seen: String::new(),
            sec_view: 0,
            sec_threats: Vec::new(),
            sec_scanning: false,
            sec_stats: Vec::new(),
            sec_elapsed: 0,
            sec_scanned: false,
            sec_defender: false,
            sec_msg: String::new(),
            sec_apps: Vec::new(),
            sec_apps_loaded: false,
            sec_apps_scroll: 0,
            sec_apps_sel: usize::MAX,
            sec_quarantine_n: security::quarantine_count(),
            boost_msg: String::new(),
            xh_msg: String::new(),
            tex_target: "plastic",
            tex_msg: String::new(),
            snd_msg: String::new(),
            tex_busy: false,
            gfx_view: 0,
            tex_scan: None,
            tiles: RefCell::new(Vec::new()),
            tex_stale: false,
            ui_msg: String::new(),
            tint_msg: String::new(),
            gbs_msg: String::new(),
            ui_busy: false,
            ui_fonts: Vec::new(),
        });
        APP.store(Box::into_raw(boxed), Relaxed);
        let a = app().unwrap();
        a.update_size();
        a.place_edit();
        a.set_edit_value(SHARED.interval_ms.load(Relaxed));
        keyclick::ON.store(a.settings.xon("kb_on"), Relaxed);
        keyclick::TRIGGER.store(
            a.settings.x("kb_trig").parse::<u32>().ok().filter(|v| *v == 2 || keys::allowed(*v)).unwrap_or(0),
            Relaxed,
        );
        keyclick::GROUP.store(if a.settings.x("kb_group") == "1" { 1 } else { 0 }, Relaxed);
        keyclick::set(&a.kb);
        macrorec::from_setting(a.settings.x("macro"));
        a.wg_load();
        a.kb_fill();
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
        update::start_check_once(); // свежий релиз на GitHub? — покажем стрелку на «Настройки»
        a.reapply_roblox_files();

        SHARED.hwnd.store(hwnd as isize, Relaxed);
        clicker::spawn_hook();
        let worker = clicker::spawn();
        keyclick::spawn();

        SetTimer(hwnd, TIMER_UI, 100, None);
        SetTimer(hwnd, TIMER_SPACE, 50, None);
        SetTimer(hwnd, TIMER_ASST, 33, None);
        // запись: события и горячие клавиши F7 (запись) / F8 (скриншот)
        rec::set_notify(hwnd as isize);
        clipedit::set_notify(hwnd as isize);
        thumbs::set_notify(hwnd as isize);
        preview::set_notify(hwnd as isize);
        player::set_notify(hwnd as isize);
        overlay::init(hinst);
        if let Some(a) = app() {
            a.reg_hotkeys();
            // экран загрузки и плавное появление окна
            a.boot = std::time::Instant::now();
        }
        SetLayeredWindowAttributes(hwnd, 0, 0, LWA_ALPHA);
        SetTimer(hwnd, TIMER_FADE, 15, None);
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
