//! Запись мыши: куда кликаешь — и повтор по кругу («макрос»).
//! Пишем только нажатия кнопок и позиции (без пути курсора), координаты фиксированные (экран).
//! Один текущий макрос; сохраняется в настройки («macro»), переживает перезапуск.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::*};

use crate::clicker;

/// Горячая клавиша «старт/стоп проигрывания» (F7). F6 дополнительно останавливает.
pub const MAC_KEY: u32 = 0x78;
const MAX_EVENTS: usize = 400;
const MAX_TOTAL_MS: u64 = 180_000; // не длиннее 3 минут
const MAX_DT: u64 = 30_000; // пауза между кликами не больше 30 с
/// Пауза между кругами проигрывания.
pub(crate) const LOOP_GAP_MS: u64 = 150;

#[derive(Clone, Copy)]
pub(crate) struct Event {
    pub x: i32,
    pub y: i32,
    pub button: u8, // 0 — левая, 1 — правая, 2 — средняя
    pub dt: u64,    // мс с предыдущего события
}

static EVENTS: Mutex<Vec<Event>> = Mutex::new(Vec::new());
static RECORDING: AtomicBool = AtomicBool::new(false);
static PLAYING: AtomicBool = AtomicBool::new(false);
static LAST_MS: AtomicU64 = AtomicU64::new(0);
static TOTAL_MS: AtomicU64 = AtomicU64::new(0);

pub fn recording() -> bool {
    RECORDING.load(Relaxed)
}
pub fn playing() -> bool {
    PLAYING.load(Relaxed)
}
pub(crate) fn count() -> usize {
    EVENTS.lock().map(|e| e.len()).unwrap_or(0)
}
pub fn total_ms() -> u64 {
    TOTAL_MS.load(Relaxed)
}

/// Таблица кликов (для отрисовки и проигрывания).
pub(crate) fn event(i: usize) -> Option<Event> {
    EVENTS.lock().ok().and_then(|e| e.get(i).copied())
}

/// Начать запись: старый макрос стирается.
pub fn start_record() {
    stop_play();
    if let Ok(mut e) = EVENTS.lock() {
        e.clear();
    }
    LAST_MS.store(0, Relaxed);
    TOTAL_MS.store(0, Relaxed);
    RECORDING.store(true, Relaxed);
}

/// Закончить запись (и сохранить вызывающая сторона).
pub fn stop_record() {
    RECORDING.store(false, Relaxed);
}

/// Стереть макрос вместе с настройкой.
pub fn clear() {
    stop_play();
    stop_record();
    if let Ok(mut e) = EVENTS.lock() {
        e.clear();
    }
    LAST_MS.store(0, Relaxed);
    TOTAL_MS.store(0, Relaxed);
}

/// F7 / кнопка «Проиграть»: переключить цикл. Возвращает «включено?».
pub fn toggle_play() -> bool {
    if PLAYING.load(Relaxed) {
        PLAYING.store(false, Relaxed);
        return false;
    }
    if count() == 0 {
        return false;
    }
    PLAYING.store(true, Relaxed);
    true
}

pub fn stop_play() {
    PLAYING.store(false, Relaxed);
}

/// Из хука мыши (любой поток): пользователь нажал кнопку.
pub(crate) fn record_click(x: i32, y: i32, button: u8) {
    if !RECORDING.load(Relaxed) {
        return;
    }
    let t = clicker::now_ms();
    let Ok(mut ev) = EVENTS.lock() else {
        return;
    };
    let total = TOTAL_MS.load(Relaxed);
    if ev.len() >= MAX_EVENTS || total >= MAX_TOTAL_MS {
        // достигли потолка — запись сама останавливается, макрос сохраняем
        RECORDING.store(false, Relaxed);
        return;
    }
    let last = LAST_MS.load(Relaxed);
    let dt = if last == 0 { 0 } else { t.saturating_sub(last) }.min(MAX_DT);
    ev.push(Event { x, y, button, dt });
    LAST_MS.store(t, Relaxed);
    TOTAL_MS.store(total + dt, Relaxed);
}

/// Сериализация в настройки («macro»).
pub fn to_setting() -> String {
    let Ok(ev) = EVENTS.lock() else {
        return String::new();
    };
    if ev.is_empty() {
        return String::new();
    }
    let mut s = String::with_capacity(ev.len() * 22);
    for e in ev.iter() {
        s.push_str(&e.x.to_string());
        s.push(',');
        s.push_str(&e.y.to_string());
        s.push(',');
        s.push_str(&e.button.to_string());
        s.push(',');
        s.push_str(&e.dt.to_string());
        s.push(';');
    }
    s
}

/// Загрузить из настроек (терпимо к битым данным).
pub fn from_setting(s: &str) {
    let mut ev: Vec<Event> = Vec::new();
    let mut total: u64 = 0;
    for part in s.split(';') {
        let p = part.trim();
        if p.is_empty() {
            continue;
        }
        let mut it = p.split(',');
        let (Some(x), Some(y), Some(b), Some(dt)) = (it.next(), it.next(), it.next(), it.next()) else {
            continue;
        };
        let (Ok(x), Ok(y), Ok(b), Ok(dt)) = (x.trim().parse::<i32>(), y.trim().parse::<i32>(), b.trim().parse::<u8>(), dt.trim().parse::<u64>()) else {
            continue;
        };
        if b > 2 {
            continue;
        }
        total += dt;
        ev.push(Event { x, y, button: b, dt });
        if ev.len() >= MAX_EVENTS {
            break;
        }
    }
    if let Ok(mut g) = EVENTS.lock() {
        *g = ev;
    }
    TOTAL_MS.store(total, Relaxed);
    LAST_MS.store(0, Relaxed);
}

/// Клик по координате (проигрывание). Окно автокликера не трогаем — такие клики пропускаем.
pub(crate) fn fire(ev: &Event) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::SetCursorPos;
    if crate::filter::pick_kind(ev.x, ev.y) == 1 {
        return false; // наш собственный интерфейс — пропускаем
    }
    unsafe {
        SetCursorPos(ev.x, ev.y);
    }
    if clicker::SHARED.game_clicks.load(Relaxed) {
        crate::clicker::press(ev.button, true);
        std::thread::sleep(std::time::Duration::from_millis(20));
        crate::clicker::press(ev.button, false);
    } else {
        crate::clicker::click(ev.button);
    }
    true
}
