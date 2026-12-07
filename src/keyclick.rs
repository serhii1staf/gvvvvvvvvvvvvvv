//! «Клики на клавишах»: держишь назначенную клавишу — программа сама повторяет её нажатия
//! (прыжок на пробеле, наклоны на Q/E…) или кликает мышью — с твоей задержкой в мс.
//!
//! Режим «Клавиша» (повтор): настоящее нажатие клавиши перехватываем хуком клавиатуры (WH_KEYBOARD_LL),
//! чтобы игра видела только наши ровные нажатия «нажал — отпустил», пока клавиша держится.
//! Отпустил — повтор сразу останавливается. Наши собственные нажатия помечены MAGIC — хук их пропускает.
//!
//! Отдельный поток, работает независимо от главного переключателя кликера. С окном общается
//! только через атомики: до 6 привязок упакованы каждая в один u64 (vk | действие << 8 | мс << 16).

use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST, THREAD_PRIORITY_TIME_CRITICAL,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    MapVirtualKeyW, SendInput, INPUT, INPUT_KEYBOARD, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE,
    MAPVK_VK_TO_VSC,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, SetWindowsHookExW, HC_ACTION, KBDLLHOOKSTRUCT, MSG, WH_KEYBOARD_LL, WM_KEYDOWN,
    WM_SYSKEYDOWN,
};

use crate::clicker::{self, MAGIC, SHARED};

/// Сколько клавиш можно назначить.
pub const MAX: usize = 6;
/// Задержка по умолчанию для новой клавиши.
pub const DEFAULT_MS: u32 = 100;
/// Действие «повторять саму клавишу».
pub const KEY: u8 = 3;

/// Клики на клавишах включены.
pub static ON: AtomicBool = AtomicBool::new(false);
/// Сколько нажатий / кликов сделано (для окна).
pub static CLICKS: AtomicU64 = AtomicU64::new(0);
/// Какая клавиша работает прямо сейчас (0 — ни одна).
pub static ACTIVE: AtomicU32 = AtomicU32::new(0);
/// Хук клавиатуры встал (без него режим «Клавиша» не работает).
pub static HOOK_OK: AtomicBool = AtomicBool::new(false);
/// Открыт чат игры («/» в Roblox) — пока пишешь, ничего не повторяем и не кликаем.
/// Закрывается Enter, Esc или кликом мышью.
static CHAT: AtomicBool = AtomicBool::new(false);
/// Нажатие Win съели — и отпускание тоже.
static WIN_SWALLOW: AtomicBool = AtomicBool::new(false);
/// Общая кнопка-запуск: держишь её — работают ВСЕ назначенные клавиши (0 — нет, 2 — ПКМ, иначе vk).
pub static TRIGGER: AtomicU32 = AtomicU32::new(0);
/// Как работают от общей кнопки: 0 — все разом (каждая со своей задержкой), 1 — по очереди.
pub static GROUP: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// «Без кнопки Win в игре»: пока окно игры впереди, Win не открывает «Пуск» и не сворачивает игру.
pub static NO_WIN: AtomicBool = AtomicBool::new(false);
/// Процесс игры (0 — игры нет) — главное окно обновляет раз в тик.
pub static GAME_PID: AtomicU32 = AtomicU32::new(0);

/// Окно игры сейчас на переднем плане.
fn game_in_front() -> bool {
    let pid = GAME_PID.load(Relaxed);
    if pid == 0 {
        return false;
    }
    unsafe {
        let w = GetForegroundWindow();
        if w.is_null() {
            return false;
        }
        let mut p = 0u32;
        GetWindowThreadProcessId(w, &mut p);
        p == pid
    }
}

pub fn chat_open() -> bool {
    CHAT.load(Relaxed)
}

#[allow(clippy::declare_interior_mutable_const)]
const ZERO: AtomicU64 = AtomicU64::new(0);
static SLOTS: [AtomicU64; MAX] = [ZERO; MAX];

#[allow(clippy::declare_interior_mutable_const)]
const NO: AtomicBool = AtomicBool::new(false);
/// Клавиша назначена в режиме «Клавиша» (её настоящие нажатия перехватываем).
static KEY_MODE: [AtomicBool; 256] = [NO; 256];
/// Клавиша физически зажата (по данным хука, без наших собственных нажатий).
static PHYS: [AtomicBool; 256] = [NO; 256];
/// Текущее нажатие перехвачено (до игры не дошло) — повторяем сами; отпускание тоже съедаем.
static SWALLOW: [AtomicBool; 256] = [NO; 256];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Bind {
    /// виртуальный код клавиши (0 — ещё не назначена)
    pub vk: u32,
    /// 0 — ЛКМ, 1 — ПКМ, 2 — СКМ, 3 — повторять саму клавишу
    pub button: u8,
    /// задержка между нажатиями, мс
    pub ms: u32,
}

impl Bind {
    pub fn new() -> Self {
        Bind { vk: 0, button: KEY, ms: DEFAULT_MS }
    }
}

fn pack(b: &Bind) -> u64 {
    (b.vk as u64 & 0xFF) | ((b.button as u64 & 0xFF) << 8) | ((b.ms as u64 & 0xFFFF_FFFF) << 16)
}

fn unpack(v: u64) -> Bind {
    Bind { vk: (v & 0xFF) as u32, button: ((v >> 8) & 0xFF) as u8, ms: (v >> 16) as u32 }
}

/// Мышиные «клавиши» (боковые кнопки и т.п.) повторять как клавишу нельзя — только кликать.
pub fn is_mouse(vk: u32) -> bool {
    vk <= 6
}

/// Передать список потоку и хуку.
pub fn set(list: &[Bind]) {
    for (i, slot) in SLOTS.iter().enumerate() {
        slot.store(list.get(i).map(pack).unwrap_or(0), Relaxed);
    }
    for (vk, m) in KEY_MODE.iter().enumerate() {
        let on = list.iter().any(|b| b.vk as usize == vk && b.vk != 0 && b.button == KEY && !is_mouse(b.vk));
        m.store(on, Relaxed);
    }
}

/// Из строки настроек: "81:3:100,32:3:50,69:0:60".
pub fn parse(s: &str) -> Vec<Bind> {
    let mut v = Vec::new();
    for part in s.split(',') {
        let mut it = part.split(':').map(|x| x.trim().parse::<u32>().ok());
        if let (Some(Some(vk)), Some(Some(b)), Some(Some(ms))) = (it.next(), it.next(), it.next()) {
            if crate::keys::allowed(vk) && b <= 3 && v.len() < MAX && !v.iter().any(|x: &Bind| x.vk == vk) {
                let b = if b == KEY as u32 && is_mouse(vk) { 0 } else { b as u8 };
                v.push(Bind { vk, button: b, ms: ms.clamp(1, crate::MAX_INTERVAL) });
            }
        }
    }
    v
}

/// В строку настроек (неназначенные клавиши не сохраняем).
pub fn format(list: &[Bind]) -> String {
    list.iter()
        .filter(|b| b.vk != 0)
        .map(|b| format!("{}:{}:{}", b.vk, b.button, b.ms))
        .collect::<Vec<_>>()
        .join(",")
}

/// Короткое название действия.
pub fn button_name(b: u8) -> &'static str {
    match b {
        KEY => "повтор",
        1 => "ПКМ",
        2 => "СКМ",
        _ => "ЛКМ",
    }
}

pub fn spawn() {
    let _ = std::thread::Builder::new().name("key-hook".into()).spawn(|| unsafe {
        // хук стоит на пути КАЖДОГО нажатия клавиши — отвечать мгновенно, даже когда игра грузит CPU
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        let h = SetWindowsHookExW(WH_KEYBOARD_LL, Some(kb_hook), GetModuleHandleW(null_mut()), 0);
        HOOK_OK.store(!h.is_null(), Relaxed);
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {}
    });
    let _ = std::thread::Builder::new().name("key-clicks".into()).spawn(worker);
}

unsafe extern "system" fn kb_hook(code: i32, wp: usize, lp: isize) -> isize {
    if code == HC_ACTION as i32 && lp != 0 {
        let k = &*(lp as *const KBDLLHOOKSTRUCT);
        if k.dwExtraInfo != MAGIC {
            let vk = (k.vkCode & 0xFF) as usize;
            let down = wp == WM_KEYDOWN as usize || wp == WM_SYSKEYDOWN as usize;
            // кнопка Win в игре: «Пуск» выкидывал из игры посреди боя
            if (vk == 0x5B || vk == 0x5C) && NO_WIN.load(Relaxed) {
                if down {
                    let sw = game_in_front();
                    WIN_SWALLOW.store(sw, Relaxed);
                    if sw {
                        return 1;
                    }
                } else if WIN_SWALLOW.swap(false, Relaxed) {
                    return 1;
                }
            }
            let was = PHYS[vk].swap(down, Relaxed);
            if down && !was {
                match vk {
                    // «/» — открыть чат (Roblox); только если клики на клавишах включены и мы в игре
                    0xBF if ON.load(Relaxed) && crate::filter::allowed() => CHAT.store(true, Relaxed),
                    0x0D | 0x1B => CHAT.store(false, Relaxed),
                    _ => {}
                }
            }
            if KEY_MODE[vk].load(Relaxed) {
                if down {
                    // решаем один раз — на новое нажатие (автоповтор Windows решения не меняет)
                    if !was {
                        let sw = ON.load(Relaxed)
                            && !SHARED.capturing.load(Relaxed)
                            && !CHAT.load(Relaxed)
                            && crate::filter::allowed();
                        SWALLOW[vk].store(sw, Relaxed);
                    }
                    if SWALLOW[vk].load(Relaxed) {
                        return 1;
                    }
                } else if SWALLOW[vk].swap(false, Relaxed) {
                    return 1; // нажатие съели — и отпускание тоже (игра его не видела)
                }
            }
        }
    }
    CallNextHookEx(null_mut(), code, wp, lp)
}

/// Нажать / отпустить клавишу (с меткой MAGIC; скан-код — игры читают клавиатуру по нему).
fn key_send(vk: u32, down: bool) {
    unsafe {
        let sc = MapVirtualKeyW(vk, MAPVK_VK_TO_VSC);
        let ext = matches!(vk, 0x21..=0x2E | 0x5B..=0x5D | 0x6F | 0x90 | 0xA3 | 0xA5);
        let mut i: INPUT = std::mem::zeroed();
        i.r#type = INPUT_KEYBOARD;
        i.Anonymous.ki.wVk = vk as u16;
        i.Anonymous.ki.wScan = sc as u16;
        let mut f = if down { 0 } else { KEYEVENTF_KEYUP };
        if sc != 0 {
            f |= KEYEVENTF_SCANCODE;
        }
        if ext {
            f |= KEYEVENTF_EXTENDEDKEY;
        }
        i.Anonymous.ki.dwFlags = f;
        i.Anonymous.ki.dwExtraInfo = MAGIC;
        SendInput(1, &i, std::mem::size_of::<INPUT>() as i32);
    }
}

/// Отпустить то, что нажато нами: кнопку мыши или клавишу vk.
fn release(what: u8, vk: u32) {
    if what == KEY {
        key_send(vk, false);
    } else {
        clicker::press(what, false);
    }
}

#[derive(Clone, Copy)]
struct Slot {
    vk: u32,
    /// клавишу отпускали после включения / назначения (иначе не начинаем — чтобы не сработать
    /// от самого нажатия при назначении)
    armed: bool,
    /// клавиша сейчас держится и мы работаем
    active: bool,
    /// клавиша была зажата на прошлом шаге (для трассировки)
    was_down: bool,
    /// что сейчас нажато нами (кнопка мыши 0–2 или KEY) и когда отпустить
    held: Option<u8>,
    release_at: Instant,
    /// когда следующее нажатие
    due: Instant,
}

/// Общая кнопка-запуск зажата? 2 — ПКМ (по хуку мыши), 4–6 — кнопки мыши, остальное — клавиатура (по хуку).
fn trigger_down(vk: u32) -> bool {
    match vk {
        0 => false,
        2 if SHARED.hook_ok.load(Relaxed) => SHARED.phys_rmb.load(Relaxed),
        v if is_mouse(v) => clicker::key_down(v),
        v if HOOK_OK.load(Relaxed) => PHYS[(v & 0xFF) as usize].load(Relaxed),
        v => clicker::key_down(v),
    }
}

/// Нажать (и запланировать отпускание): клавишу в режиме «Клавиша» или кнопку мыши.
/// Возвращает, что нажато (для отпускания), и паузу.
fn tap(b: &Bind, game: bool, min_gap: u64) -> (Option<u8>, Duration) {
    let ms = b.ms.max(1) as u64;
    let key_mode = b.button == KEY && !is_mouse(b.vk);
    // игра смотрит на клавиши и кнопки раз в кадр: нажатие держим хотя бы кадр с запасом
    // (клавиши — всегда; мышь — в режиме «Игровые клики», как у кликера)
    let gap = if game || key_mode {
        Duration::from_millis((ms / 2).clamp(min_gap, clicker::GAME_GAP_MAX_MS))
    } else {
        Duration::ZERO
    };
    CLICKS.fetch_add(1, Relaxed);
    if key_mode {
        key_send(b.vk, true);
        (Some(KEY), gap)
    } else if gap.is_zero() {
        clicker::click(b.button);
        (None, gap)
    } else {
        clicker::nudge(1); // Roblox засчитывает клик по интерфейсу только после движения мыши
        clicker::press(b.button, true);
        clicker::nudge(-1);
        (Some(b.button), gap)
    }
}

/// Следующее время после нажатия: через задержку, но отпущенным побыть не меньше паузы;
/// долг не копим (если поток задержался — считаем от «сейчас», без очереди нажатий).
fn next_due(due: Instant, now: Instant, ms: u32, gap: Duration) -> Instant {
    let ms = Duration::from_millis(ms.max(1) as u64);
    let base = if now.saturating_duration_since(due) > ms { now } else { due };
    (base + ms).max(now + gap * 2)
}

fn worker() {
    unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
    }
    let t0 = Instant::now();
    let mut lmb_seen = SHARED.lmb_presses.load(Relaxed);
    let mut st = [Slot { vk: 0, armed: false, active: false, was_down: false, held: None, release_at: t0, due: t0 }; MAX];
    // общая кнопка-запуск: отпускали ли её после включения, по очереди — чья очередь и что нажато
    let mut trig_armed = false;
    let mut trig_was = false;
    let mut turn = 0usize;
    let mut turn_due = t0;
    let mut turn_held: Option<(u8, u32)> = None;
    let mut turn_release = t0;
    let mut turn_on = false;

    loop {
        if SHARED.quit.load(Relaxed) {
            break;
        }
        let binds: [Bind; MAX] = std::array::from_fn(|i| unpack(SLOTS[i].load(Relaxed)));
        let on = ON.load(Relaxed) && !SHARED.capturing.load(Relaxed) && binds.iter().any(|b| b.vk != 0);
        if !on {
            for s in st.iter_mut() {
                if let Some(w) = s.held.take() {
                    release(w, s.vk);
                }
                s.armed = false;
                s.active = false;
            }
            if let Some((w, vk)) = turn_held.take() {
                release(w, vk);
            }
            trig_armed = false;
            ACTIVE.store(0, Relaxed);
            std::thread::sleep(Duration::from_millis(15));
            continue;
        }

        // клик мышью закрывает чат (фокус уходит из поля ввода в игру)
        let lp = SHARED.lmb_presses.load(Relaxed);
        if lp != lmb_seen {
            lmb_seen = lp;
            CHAT.store(false, Relaxed);
        }
        // кэшируется по активному окну — дёшево; в чате — пауза
        let allowed = crate::filter::allowed() && !CHAT.load(Relaxed);
        let game = SHARED.game_clicks.load(Relaxed);
        let min_gap = if SHARED.turbo.load(Relaxed) { clicker::TURBO_GAP_MS } else { clicker::GAME_GAP_MIN_MS };
        let hook = HOOK_OK.load(Relaxed);
        let now = Instant::now();
        let mut wake = now + Duration::from_millis(4);
        let mut active_vk = 0u32;

        // общая кнопка-запуск (например, ПКМ): держишь — работают все назначенные клавиши
        let tvk = TRIGGER.load(Relaxed);
        let tdown = trigger_down(tvk);
        if !tdown {
            trig_armed = true;
        }
        if tdown != trig_was {
            trig_was = tdown;
            crate::trace(&format!("kb: запуск {:#x} {} allowed={allowed}", tvk, if tdown { "зажат" } else { "отпущен" }));
        }
        let trig = tdown && trig_armed && allowed;
        let in_turn = GROUP.load(Relaxed) == 1;

        for (s, b) in st.iter_mut().zip(binds.iter()) {
            if s.vk != b.vk {
                // клавишу сменили — ждём, пока новую отпустят
                if let Some(w) = s.held.take() {
                    release(w, s.vk);
                }
                s.vk = b.vk;
                s.armed = false;
                s.active = false;
            }
            // отпустить нажатое, когда пауза прошла (даже если клавишу уже отпустили)
            if let Some(w) = s.held {
                if now >= s.release_at {
                    release(w, s.vk);
                    s.held = None;
                } else {
                    wake = wake.min(s.release_at);
                }
            }
            if b.vk == 0 {
                continue;
            }
            let key_mode = b.button == KEY && !is_mouse(b.vk);
            let vk = (b.vk & 0xFF) as usize;
            // в режиме «Клавиша» GetAsyncKeyState видит и наши нажатия — берём настоящее состояние из хука
            let own = if key_mode { hook && PHYS[vk].load(Relaxed) } else { clicker::key_down(b.vk) };
            if !own {
                if s.was_down {
                    crate::trace(&format!("kb: отпущена vk={:#x}", b.vk));
                }
                s.was_down = false;
                s.armed = true;
            }
            // сам держишь эту же кнопку мыши — не мешаем
            let phys = match (key_mode, b.button) {
                (false, 0) => SHARED.phys_lmb.load(Relaxed),
                (false, 1) => SHARED.phys_rmb.load(Relaxed),
                _ => false,
            };
            let own_ok = own
                && s.armed
                && allowed
                && !phys
                // нажатие клавиши не перехвачено (было не в игре / в чате) — клавиша работает как обычно
                && (!key_mode || SWALLOW[vk].load(Relaxed));
            if own && !s.was_down {
                s.was_down = true;
                crate::trace(&format!(
                    "kb: нажата vk={:#x} действие={} armed={} ok={own_ok} allowed={allowed} swallow={} lmb={}",
                    b.vk,
                    b.button,
                    s.armed,
                    SWALLOW[vk].load(Relaxed),
                    SHARED.phys_lmb.load(Relaxed)
                ));
            }
            // от общей кнопки «все разом» — каждая клавиша со своей задержкой
            let go = own_ok || (trig && !in_turn && !phys);
            if !go {
                s.active = false;
                continue;
            }
            if !s.active {
                // только что начали — первое нажатие сразу
                s.active = true;
                s.due = now;
            }
            active_vk = b.vk;
            if s.held.is_none() && now >= s.due {
                let (held, gap) = tap(b, game, min_gap);
                s.held = held;
                s.release_at = now + gap;
                if held.is_some() {
                    wake = wake.min(s.release_at);
                }
                s.due = next_due(s.due, now, b.ms, gap);
            }
            wake = wake.min(s.due);
        }

        // общая кнопка «по очереди»: Q → E → пробел → Q…, после каждой — её задержка
        if let Some((w, vk)) = turn_held {
            if now >= turn_release {
                release(w, vk);
                turn_held = None;
            } else {
                wake = wake.min(turn_release);
            }
        }
        if trig && in_turn {
            let list: Vec<&Bind> = binds.iter().filter(|b| b.vk != 0).collect();
            if !list.is_empty() {
                if !turn_on {
                    turn_on = true;
                    turn_due = now; // только что зажал — первое сразу
                }
                if turn_held.is_none() && now >= turn_due {
                    let b = list[turn % list.len()];
                    turn += 1;
                    let (held, gap) = tap(b, game, min_gap);
                    turn_held = held.map(|w| (w, b.vk));
                    turn_release = now + gap;
                    turn_due = next_due(turn_due, now, b.ms, gap);
                }
                active_vk = list[turn.saturating_sub(1) % list.len()].vk;
                wake = wake.min(turn_due);
            }
        } else if turn_on {
            turn_on = false;
            turn = 0;
        }
        ACTIVE.store(active_vk, Relaxed);

        // только спим (таймер Windows 1 мс), процессор не крутим; клавиши опрашиваем не реже 4 мс
        let left = wake.saturating_duration_since(Instant::now());
        std::thread::sleep(left.clamp(Duration::from_micros(500), Duration::from_millis(4)));
    }

    for s in st.iter() {
        if let Some(w) = s.held {
            release(w, s.vk);
        }
    }
    if let Some((w, vk)) = turn_held {
        release(w, vk);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let b = Bind { vk: 0x51, button: KEY, ms: 600_000 };
        assert_eq!(unpack(pack(&b)), b);
    }
}
