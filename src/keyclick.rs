//! «Клики на клавишах»: держишь назначенную клавишу — программа сама кликает выбранной кнопкой
//! мыши с твоей задержкой (в мс). Сама клавиша при этом доходит до игры как обычно.
//!
//! Отдельный поток, работает независимо от главного переключателя кликера. С окном общается
//! только через атомики: до 6 привязок упакованы каждая в один u64 (vk | кнопка << 8 | мс << 16).

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST};

use crate::clicker::{self, SHARED};

/// Сколько клавиш можно назначить.
pub const MAX: usize = 6;
/// Задержка по умолчанию для новой клавиши.
pub const DEFAULT_MS: u32 = 100;

/// Клики на клавишах включены.
pub static ON: AtomicBool = AtomicBool::new(false);
/// Сколько кликов сделано (для окна).
pub static CLICKS: AtomicU64 = AtomicU64::new(0);
/// Какая клавиша кликает прямо сейчас (0 — ни одна).
pub static ACTIVE: AtomicU32 = AtomicU32::new(0);

#[allow(clippy::declare_interior_mutable_const)]
const ZERO: AtomicU64 = AtomicU64::new(0);
static SLOTS: [AtomicU64; MAX] = [ZERO; MAX];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Bind {
    /// виртуальный код клавиши (0 — ещё не назначена)
    pub vk: u32,
    /// 0 — левая, 1 — правая, 2 — средняя
    pub button: u8,
    /// задержка между кликами, мс
    pub ms: u32,
}

impl Bind {
    pub fn new() -> Self {
        Bind { vk: 0, button: 0, ms: DEFAULT_MS }
    }
}

fn pack(b: &Bind) -> u64 {
    (b.vk as u64 & 0xFF) | ((b.button as u64 & 0xFF) << 8) | ((b.ms as u64 & 0xFFFF_FFFF) << 16)
}

fn unpack(v: u64) -> Bind {
    Bind { vk: (v & 0xFF) as u32, button: ((v >> 8) & 0xFF) as u8, ms: (v >> 16) as u32 }
}

/// Передать список потоку.
pub fn set(list: &[Bind]) {
    for (i, slot) in SLOTS.iter().enumerate() {
        slot.store(list.get(i).map(pack).unwrap_or(0), Relaxed);
    }
}

/// Из строки настроек: "81:0:100,69:1:50".
pub fn parse(s: &str) -> Vec<Bind> {
    let mut v = Vec::new();
    for part in s.split(',') {
        let mut it = part.split(':').map(|x| x.trim().parse::<u32>().ok());
        if let (Some(Some(vk)), Some(Some(b)), Some(Some(ms))) = (it.next(), it.next(), it.next()) {
            if crate::keys::allowed(vk) && b <= 2 && v.len() < MAX && !v.iter().any(|x: &Bind| x.vk == vk) {
                v.push(Bind { vk, button: b as u8, ms: ms.clamp(1, crate::MAX_INTERVAL) });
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

/// Короткое имя кнопки мыши.
pub fn button_name(b: u8) -> &'static str {
    match b {
        1 => "ПКМ",
        2 => "СКМ",
        _ => "ЛКМ",
    }
}

pub fn spawn() {
    let _ = std::thread::Builder::new().name("key-clicks".into()).spawn(worker);
}

#[derive(Clone, Copy)]
struct Slot {
    vk: u32,
    /// клавишу отпускали после включения / назначения (иначе не начинаем — чтобы не кликнуть
    /// от самого нажатия при назначении)
    armed: bool,
    /// клавиша сейчас держится и мы кликаем
    active: bool,
    /// какая кнопка мыши сейчас нажата нами и когда её отпустить
    held: Option<u8>,
    release_at: Instant,
    /// когда следующий клик
    due: Instant,
}

fn worker() {
    unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
    }
    let t0 = Instant::now();
    let mut st = [Slot { vk: 0, armed: false, active: false, held: None, release_at: t0, due: t0 }; MAX];

    loop {
        if SHARED.quit.load(Relaxed) {
            break;
        }
        let binds: [Bind; MAX] = std::array::from_fn(|i| unpack(SLOTS[i].load(Relaxed)));
        let on = ON.load(Relaxed) && !SHARED.capturing.load(Relaxed) && binds.iter().any(|b| b.vk != 0);
        if !on {
            for s in st.iter_mut() {
                if let Some(b) = s.held.take() {
                    clicker::press(b, false);
                }
                s.armed = false;
                s.active = false;
            }
            ACTIVE.store(0, Relaxed);
            std::thread::sleep(Duration::from_millis(15));
            continue;
        }

        // кэшируется по активному окну — дёшево
        let allowed = crate::filter::allowed();
        let game = SHARED.game_clicks.load(Relaxed);
        let min_gap = if SHARED.turbo.load(Relaxed) { clicker::TURBO_GAP_MS } else { clicker::GAME_GAP_MIN_MS };
        let now = Instant::now();
        let mut wake = now + Duration::from_millis(4);
        let mut active_vk = 0u32;

        for (s, b) in st.iter_mut().zip(binds.iter()) {
            if s.vk != b.vk {
                // клавишу сменили — ждём, пока новую отпустят
                if let Some(btn) = s.held.take() {
                    clicker::press(btn, false);
                }
                s.vk = b.vk;
                s.armed = false;
                s.active = false;
            }
            // отпустить кнопку мыши, когда пауза прошла (даже если клавишу уже отпустили)
            if let Some(btn) = s.held {
                if now >= s.release_at {
                    clicker::press(btn, false);
                    s.held = None;
                } else {
                    wake = wake.min(s.release_at);
                }
            }
            if b.vk == 0 {
                continue;
            }
            if !clicker::key_down(b.vk) {
                s.armed = true;
                s.active = false;
                continue;
            }
            // сам держишь эту же кнопку мыши — не мешаем
            let phys = match b.button {
                0 => SHARED.phys_lmb.load(Relaxed),
                1 => SHARED.phys_rmb.load(Relaxed),
                _ => false,
            };
            if !s.armed || !allowed || phys {
                s.active = false;
                continue;
            }
            if !s.active {
                // только что нажал — первый клик сразу
                s.active = true;
                s.due = now;
            }
            active_vk = b.vk;
            if s.held.is_none() && now >= s.due {
                let ms = b.ms.max(1) as u64;
                // как у кликера: в игровом режиме кнопка побудет нажатой хотя бы кадр, иначе игра не увидит
                let gap = if game {
                    Duration::from_millis((ms / 2).clamp(min_gap, clicker::GAME_GAP_MAX_MS))
                } else {
                    Duration::ZERO
                };
                if gap.is_zero() {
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
                // следующий клик — через задержку; кнопка должна побыть и отпущенной не меньше паузы
                // (долг не копим: если поток задержался — считаем от «сейчас», без очереди кликов)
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
        if let Some(b) = s.held {
            clicker::press(b, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let b = Bind { vk: 0x51, button: 1, ms: 600_000 };
        assert_eq!(unpack(pack(&b)), b);
    }
}
