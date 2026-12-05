//! Настройки: %APPDATA%\AutoClicker\settings.ini (простые строки key=value).

use std::path::PathBuf;
use std::sync::atomic::Ordering::Relaxed;

use crate::clicker::SHARED;

pub struct Settings {
    pub indicator: bool,
}

fn path() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA")?;
    Some(PathBuf::from(base).join("AutoClicker").join("settings.ini"))
}

pub fn load() -> Settings {
    let mut s = Settings { indicator: true };
    let Some(p) = path() else { return s };
    let Ok(text) = std::fs::read_to_string(p) else { return s };
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        let v = v.trim();
        let n = v.parse::<u32>().ok();
        match (k.trim(), n) {
            ("interval", Some(n)) if (1..=crate::MAX_INTERVAL).contains(&n) => {
                SHARED.interval_ms.store(n, Relaxed)
            }
            ("hotkey", Some(n)) if crate::keys::allowed(n) => SHARED.hotkey.store(n, Relaxed),
            // "mode" (с v2.1): 0 — держу ЛКМ, 1 — клавиша вкл/выкл, 2 — держу клавишу.
            // Старый ключ "trigger" из v2.0 намеренно игнорируем: по умолчанию теперь «держу ЛКМ».
            ("mode", Some(n)) if n <= 2 => SHARED.trigger.store(n as u8, Relaxed),
            ("button", Some(n)) if n <= 2 => SHARED.button.store(n as u8, Relaxed),
            ("action", Some(n)) if n <= 1 => SHARED.action.store(n as u8, Relaxed),
            ("indicator", Some(n)) => s.indicator = n != 0,
            _ => {}
        }
    }
    s
}

pub fn save(s: &Settings) {
    let Some(p) = path() else { return };
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let text = format!(
        "interval={}\r\nhotkey={}\r\nmode={}\r\nbutton={}\r\naction={}\r\nindicator={}\r\n",
        SHARED.interval_ms.load(Relaxed),
        SHARED.hotkey.load(Relaxed),
        SHARED.trigger.load(Relaxed),
        SHARED.button.load(Relaxed),
        SHARED.action.load(Relaxed),
        s.indicator as u8,
    );
    let _ = std::fs::write(p, text);
}
