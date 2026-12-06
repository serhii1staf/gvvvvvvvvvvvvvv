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
    CallNextHookEx, GetMessageW, SetWindowsHookExW, HC_ACTION, KBDLLHOOKSTRUCT, MSG, WH_KEYBOARD_LL, WM_KEYDOWN,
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

fn worker() {
    unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
    }
    let t0 = Instant::now();
    let mut lmb_seen = SHARED.lmb_presses.load(Relaxed);
    let mut st = [Slot { vk: 0, armed: false, active: false, was_down: false, held: None, release_at: t0, due: t0 }; MAX];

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
            let down = if key_mode { hook && PHYS[vk].load(Relaxed) } else { clicker::key_down(b.vk) };
            if !down {
                if s.was_down {
                    crate::trace(&format!("kb: отпущена vk={:#x}", b.vk));
                }
                s.was_down = false;
                s.armed = true;
                s.active = false;
                continue;
            }
            let ok = if key_mode {
                // нажатие не перехвачено (было не в игре / в окне автокликера) — клавиша работает как обычно
                SWALLOW[vk].load(Relaxed) && allowed
            } else {
                // сам держишь эту же кнопку мыши — не мешаем
                let phys = match b.button {
                    0 => SHARED.phys_lmb.load(Relaxed),
                    1 => SHARED.phys_rmb.load(Relaxed),
                    _ => false,
                };
                allowed && !phys
            };
            if !s.was_down {
                s.was_down = true;
                crate::trace(&format!(
                    "kb: нажата vk={:#x} действие={} armed={} ok={} allowed={} swallow={} lmb={}",
                    b.vk,
                    b.button,
                    s.armed,
                    ok,
                    allowed,
                    SWALLOW[vk].load(Relaxed),
                    SHARED.phys_lmb.load(Relaxed)
                ));
            }
            if !s.armed || !ok {
                s.active = false;
                continue;
            }
            if !s.active {
                // только что нажал — первое нажатие сразу
                s.active = true;
                s.due = now;
            }
            active_vk = b.vk;
            if s.held.is_none() && now >= s.due {
                let ms = b.ms.max(1) as u64;
                // игра смотрит на клавиши и кнопки раз в кадр: нажатие держим хотя бы кадр с запасом
                // (клавиши — всегда; мышь — в режиме «Игровые клики», как у кликера)
                let gap = if game || key_mode {
                    Duration::from_millis((ms / 2).clamp(min_gap, clicker::GAME_GAP_MAX_MS))
                } else {
                    Duration::ZERO
                };
                if key_mode {
                    key_send(b.vk, true);
                    s.held = Some(KEY);
                    s.release_at = now + gap;
                    wake = wake.min(s.release_at);
                } else if gap.is_zero() {
                    clicker::click(b.button);
                } else {
                    clicker::nudge(1); // Roblox засчитывает клик по интерфейсу только после движения мыши
                    clicker::press(b.button, true);
                    clicker::nudge(-1);
                    s.held = Some(b.button);
                    s.release_at = now + gap;
                    wake = wake.min(s.release_at);
                }
                CLICKS.fetch_add(1, Relaxed);
                // следующее — через задержку; отпущенной клавиша / кнопка побудет не меньше паузы
                // (долг не копим: если поток задержался — считаем от «сейчас», без очереди нажатий)
                let base = if now.saturating_duration_since(s.due) > Duration::from_millis(ms) { now } else { s.due };
                s.due = base + Duration::from_millis(ms);
                if s.due < now + gap * 2 {
                    s.due = now + gap * 2;
                }
            }
            wake = wake.min(s.due);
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
