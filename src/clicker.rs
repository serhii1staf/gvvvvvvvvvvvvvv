//! Поток кликера: следит за горячей клавишей и шлёт клики через SendInput.
//! С окном общается только через атомики и PostMessage — без блокировок.

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, AtomicU8, Ordering::*};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_MOUSE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
    MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW;

/// Метка наших собственных кликов (dwExtraInfo). Окно игнорирует такие клики по себе.
pub const MAGIC: usize = 0x4143_4C4B; // "ACLK"

/// Сообщение окну: состояние «работает / выключено» поменялось.
pub const WM_APP_STATE: u32 = 0x8000 + 1;

pub const TRIGGER_TOGGLE: u8 = 0; // нажал — вкл, нажал ещё — выкл
pub const TRIGGER_HOLD: u8 = 1; // работает, пока клавиша зажата

pub const ACTION_CLICK: u8 = 0;
pub const ACTION_HOLD: u8 = 1;

pub struct Shared {
    pub running: AtomicBool,
    pub interval_ms: AtomicU32,
    pub hotkey: AtomicU32,
    pub trigger: AtomicU8,
    pub button: AtomicU8, // 0 левая, 1 правая, 2 средняя
    pub action: AtomicU8,
    pub capturing: AtomicBool,
    pub clicks: AtomicU64,
    pub started_ms: AtomicU64,
    pub hwnd: AtomicIsize,
    pub quit: AtomicBool,
}

pub static SHARED: Shared = Shared {
    running: AtomicBool::new(false),
    interval_ms: AtomicU32::new(50),
    hotkey: AtomicU32::new(0x75), // F6
    trigger: AtomicU8::new(TRIGGER_TOGGLE),
    button: AtomicU8::new(0),
    action: AtomicU8::new(ACTION_CLICK),
    capturing: AtomicBool::new(false),
    clicks: AtomicU64::new(0),
    started_ms: AtomicU64::new(0),
    hwnd: AtomicIsize::new(0),
    quit: AtomicBool::new(false),
};

static EPOCH: OnceLock<Instant> = OnceLock::new();

pub fn now_ms() -> u64 {
    EPOCH.get_or_init(Instant::now).elapsed().as_millis() as u64
}

pub fn key_down(vk: u32) -> bool {
    unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 }
}

fn flags_for(button: u8) -> (u32, u32) {
    match button {
        1 => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
        2 => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
        _ => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
    }
}

fn mouse(flags: u32) -> INPUT {
    unsafe {
        let mut i: INPUT = std::mem::zeroed();
        i.r#type = INPUT_MOUSE;
        i.Anonymous.mi.dwFlags = flags;
        i.Anonymous.mi.dwExtraInfo = MAGIC;
        i
    }
}

fn send(inputs: &[INPUT]) {
    unsafe {
        SendInput(inputs.len() as u32, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32);
    }
}

fn click(button: u8) {
    let (d, u) = flags_for(button);
    send(&[mouse(d), mouse(u)]);
}

fn press(button: u8, down: bool) {
    let (d, u) = flags_for(button);
    send(&[mouse(if down { d } else { u })]);
}

fn notify() {
    let h = SHARED.hwnd.load(Relaxed);
    if h != 0 {
        unsafe {
            PostMessageW(h as _, WM_APP_STATE, 0, 0);
        }
    }
}

/// Точность системного таймера 15.6 мс -> 1 мс.
pub fn enable_fast_timer() {
    unsafe {
        windows_sys::Win32::Media::timeBeginPeriod(1);
    }
}

pub fn spawn() -> std::thread::JoinHandle<()> {
    std::thread::Builder::new()
        .name("clicker".into())
        .spawn(worker)
        .expect("thread")
}

fn worker() {
    let mut was_running = false;
    let mut key_was = true; // не реагируем на клавишу, зажатую в момент запуска
    let mut wait_release = true; // после назначения клавиши ждём, пока её отпустят
    let mut held: Option<u8> = None; // какая кнопка мыши сейчас зажата нами
    let mut next = Instant::now();

    loop {
        if SHARED.quit.load(Relaxed) {
            break;
        }

        // ---------- горячая клавиша ----------
        if SHARED.capturing.load(Relaxed) {
            wait_release = true;
        } else {
            let vk = SHARED.hotkey.load(Relaxed);
            let down = key_down(vk);
            if wait_release {
                if !down {
                    wait_release = false;
                }
            } else {
                match SHARED.trigger.load(Relaxed) {
                    TRIGGER_HOLD => {
                        if down != SHARED.running.load(Relaxed) {
                            SHARED.running.store(down, Relaxed);
                        }
                    }
                    _ => {
                        if down && !key_was {
                            SHARED.running.fetch_xor(true, Relaxed);
                        }
                    }
                }
            }
            key_was = down;
        }

        // ---------- смена состояния ----------
        let running = SHARED.running.load(Relaxed);
        if running != was_running {
            was_running = running;
            if running {
                SHARED.clicks.store(0, Relaxed);
                SHARED.started_ms.store(now_ms(), Relaxed);
                next = Instant::now();
            }
            notify();
        }

        // ---------- удержание кнопки мыши ----------
        let button = SHARED.button.load(Relaxed);
        let want_hold = running && SHARED.action.load(Relaxed) == ACTION_HOLD;
        match (held, want_hold) {
            (Some(b), false) => {
                press(b, false);
                held = None;
            }
            (Some(b), true) if b != button => {
                press(b, false);
                press(button, true);
                held = Some(button);
            }
            (None, true) => {
                press(button, true);
                held = Some(button);
            }
            _ => {}
        }

        // ---------- клики ----------
        if running && !want_hold {
            let now = Instant::now();
            if now >= next {
                click(button);
                SHARED.clicks.fetch_add(1, Relaxed);
                let interval = Duration::from_millis(SHARED.interval_ms.load(Relaxed).max(1) as u64);
                next += interval;
                if next < now {
                    next = now; // отстали — долг не копим
                }
            }
            // ждём следующий клик: спим кусками (проверяя клавишу), последние мс — крутимся
            let left = next.saturating_duration_since(Instant::now());
            if left > Duration::from_millis(3) {
                let chunk = (left - Duration::from_millis(1)).min(Duration::from_millis(5));
                std::thread::sleep(chunk);
            } else if !left.is_zero() {
                std::thread::yield_now();
            }
        } else {
            std::thread::sleep(Duration::from_millis(4));
        }
    }

    if let Some(b) = held {
        press(b, false);
    }
}
