//! Превью картинок в чате с ИИ: ссылка на картинку в ответе — скачиваем в фоне и показываем в пузыре.
//! Всё тихо: если не скачалось — просто не показываем (чат без заглушек).

use std::collections::HashMap;
use std::sync::atomic::{AtomicIsize, Ordering::Relaxed};
use std::sync::mpsc::{channel, Sender};
use std::sync::Mutex;
use std::time::Instant;

use crate::gfx::Img;

static CACHE: Mutex<Option<HashMap<String, Slot>>> = Mutex::new(None);
static TX: Mutex<Option<Sender<String>>> = Mutex::new(None);
static HWND: AtomicIsize = AtomicIsize::new(0);
/// Живой прогресс загрузки картинок: сколько скачано, всего (0 — сервер не сказал), когда начали.
static PROGRESS: Mutex<Option<HashMap<String, (u64, u64, Instant)>>> = Mutex::new(None);

#[derive(Clone)]
enum Slot {
    Loading,
    /// None — не вышло (сеть/формат), Some — готово
    Ready(Option<Img>),
}

/// Прогресс для отрисовки: (скачано байт, всего байт или 0, секунд с начала).
pub fn progress(url: &str) -> Option<(u64, u64, u64)> {
    let g = PROGRESS.lock().ok()?;
    let (got, total, started) = g.as_ref()?.get(url)?;
    Some((*got, *total, started.elapsed().as_secs()))
}

pub fn progress_fraction(url: &str) -> Option<f32> {
    let (got, total, _) = progress(url)?;
    (total > 0).then(|| (got as f32 / total as f32).clamp(0.0, 1.0))
}

fn note_progress(url: &str, got: u64, total: u64) {
    if let Ok(mut g) = PROGRESS.lock() {
        let m = g.get_or_insert_with(HashMap::new);
        match m.get_mut(url) {
            Some(e) => {
                e.0 = got;
                e.1 = total;
            }
            None => {
                m.insert(url.to_string(), (got, total, Instant::now()));
            }
        }
    }
    // перерисовать окно, чтобы ход загрузки был виден
    let h = HWND.load(Relaxed);
    if h != 0 {
        unsafe {
            windows_sys::Win32::Graphics::Gdi::InvalidateRect(h as _, std::ptr::null(), 0);
        }
    }
}

fn clear_progress(url: &str) {
    if let Ok(mut g) = PROGRESS.lock() {
        if let Some(m) = g.as_mut() {
            m.remove(url);
        }
    }
}

/// Состояние для ключа кэша раскладки: 0 — грузится, 1 — готово, 2 — ошибка
pub fn slot_state(url: &str) -> u8 {
    match CACHE.lock().ok().and_then(|g| g.as_ref().and_then(|m| m.get(url).cloned())) {
        Some(Slot::Ready(Some(_))) => 1,
        Some(Slot::Ready(None)) => 2,
        _ => 0,
    }
}

pub fn set_notify(hwnd: isize) {
    HWND.store(hwnd, Relaxed);
}

/// Найти первые картинки-ссылки в тексте (http…​/файл.png). До двух штук.
pub fn image_urls(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < text.len() && out.len() < 2 {
        let rest = &text[i..];
        let Some(a) = rest.find("https://").or_else(|| rest.find("http://")) else { break };
        let start = i + a;
        let mut end = start;
        for (j, ch) in text[start..].char_indices() {
            if ch.is_whitespace() || matches!(ch, ')' | ']' | '<' | '"' | '\'' | ',' | ';' | '*' | '`') {
                break;
            }
            end = start + j + ch.len_utf8();
        }
        let url = &text[start..end];
        let lower = url.to_ascii_lowercase();
        let path = lower.split(['?', '#']).next().unwrap_or("");
        let ext_ok = [".png", ".jpg", ".jpeg", ".gif", ".webp", ".bmp"].iter().any(|e| path.ends_with(e));
        if ext_ok && url.len() > 12 {
            out.push(url.to_string());
        }
        i = end.max(start + 7);
    }
    out
}

/// Готовая картинка или None (грузится / ошибка). Первый вызов ставит в очередь.
pub fn get(url: &str) -> Option<Img> {
    let mut g = CACHE.lock().ok()?;
    let map = g.get_or_insert_with(HashMap::new);
    match map.get(url) {
        Some(Slot::Ready(v)) => return v.clone(),
        Some(Slot::Loading) => return None,
        None => {}
    }
    map.insert(url.to_string(), Slot::Loading);
    drop(g);
    if let Ok(mut t) = TX.lock() {
        if t.is_none() {
            let (tx, rx) = channel::<String>();
            let _ = std::thread::Builder::new().name("preview".into()).spawn(move || {
                while let Ok(url) = rx.recv() {
                    let img = download(&url);
                    clear_progress(&url);
                    if let Ok(mut g) = CACHE.lock() {
                        g.get_or_insert_with(HashMap::new).insert(url, Slot::Ready(img.clone()));
                    }
                    let h = HWND.load(Relaxed);
                    if h != 0 {
                        unsafe {
                            windows_sys::Win32::Graphics::Gdi::InvalidateRect(h as _, std::ptr::null(), 0);
                        }
                    }
                }
            });
            *t = Some(tx);
        }
        if let Some(tx) = t.as_ref() {
            let _ = tx.send(url.to_string());
        }
    }
    None
}

fn download(url: &str) -> Option<Img> {
    let lower = url.to_ascii_lowercase();
    let path = lower.split(['?', '#']).next().unwrap_or("");
    let ext = [".png", ".jpg", ".jpeg", ".gif", ".webp", ".bmp"]
        .iter()
        .find(|e| path.ends_with(**e))
        .copied()
        .unwrap_or(".png");
    let mut p = std::env::temp_dir().join("ac_ai_prev");
    let _ = std::fs::create_dir_all(&p);
    let name: u64 = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        url.hash(&mut h);
        h.finish()
    };
    p.push(format!("{name:x}{ext}"));
    let _ = std::fs::remove_file(&p);
    note_progress(url, 0, 0);
    match crate::net::download(url, &p, |got, total| note_progress(url, got, total)) {
        Ok(n) if (n as usize) >= 64 => {}
        _ => return None,
    }
    crate::thumbs::image_file(&p, 640)
}

