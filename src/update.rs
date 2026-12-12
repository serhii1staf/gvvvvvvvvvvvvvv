//! Обновление программы из GitHub Releases (без браузера).
//! В фоне проверяем последний релиз; если версия свежее нашей — на кнопке «Настройки»
//! появляется оранжевая стрелка, а на странице «Настройки» кнопка «Обновить».
//! Обновляем так: скачиваем установщик (AutoClicker-Setup.exe) из того же релиза,
//! тихо запускаем его и выходим — он сам закроет программу, поставит новую и запустит.
//! Ничего вне этого репозитория не скачиваем; релиз подписан тем же GitHub, что и раньше.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::Mutex;

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::net;

/// Окно уведомление об обновлении: 1 — установщик скачан и запущен, можно выходить; 0 — не вышло (см. `msg`).
pub const WM_APP_UPDATE: u32 = 0x8000 + 13;

const API_LATEST: &str = "https://api.github.com/repos/serhii1staf/gvvvvvvvvvvvvvv/releases/latest";
const ASSET_SETUP: &str = "AutoClicker-Setup.exe";

#[derive(Clone)]
pub struct UpdateInfo {
    /// тег релиза, например «v2.28.0»
    pub version: String,
    /// прямая ссылка на установщик (browser_download_url)
    url: String,
}

static INFO: Mutex<Option<UpdateInfo>> = Mutex::new(None);
static CHECKING: AtomicBool = AtomicBool::new(false);
static DOWNLOADING: AtomicBool = AtomicBool::new(false);
static DL_DONE: AtomicU64 = AtomicU64::new(0);
static DL_TOTAL: AtomicU64 = AtomicU64::new(0);
static MSG: Mutex<Option<String>> = Mutex::new(None);

pub fn current() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Доступное обновление (если проверка уже нашла его).
pub fn available() -> Option<UpdateInfo> {
    INFO.lock().ok().and_then(|i| i.clone())
}

pub fn downloading() -> bool {
    DOWNLOADING.load(Relaxed)
}

/// (скачано байт, всего; всего 0 — размер неизвестен)
pub fn progress() -> (u64, u64) {
    (DL_DONE.load(Relaxed), DL_TOTAL.load(Relaxed))
}

/// Текст об ошибке для страницы «Настройки» (или None).
pub fn msg() -> Option<String> {
    MSG.lock().ok().and_then(|m| m.clone())
}

fn set_msg(s: &str) {
    if let Ok(mut m) = MSG.lock() {
        *m = Some(s.to_string());
    }
}

fn parse_ver(s: &str) -> Option<Vec<u64>> {
    let t = s.trim();
    let t = t.strip_prefix('v').unwrap_or(t);
    let mut out = Vec::new();
    for part in t.split('.') {
        let n: u64 = part.trim().parse().ok()?;
        out.push(n);
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

fn is_newer(new: &[u64], cur: &[u64]) -> bool {
    for i in 0..new.len().max(cur.len()) {
        let a = new.get(i).copied().unwrap_or(0);
        let b = cur.get(i).copied().unwrap_or(0);
        if a != b {
            return a > b;
        }
    }
    false
}

/// Проверка в фоне (один раз за запуск программы). Ошибки — молчком: просто не будет индикатора.
pub fn start_check_once() {
    if CHECKING.swap(true, Relaxed) {
        return;
    }
    std::thread::spawn(|| {
        let Some(v) = net::get_json(API_LATEST) else { return };
        let Some(tag) = v.get("tag_name").and_then(|t| t.as_str()) else { return };
        let (Some(latest), Some(cur)) = (parse_ver(tag), parse_ver(current())) else { return };
        if !is_newer(&latest, &cur) {
            return;
        }
        let Some(assets) = v.get("assets").and_then(|a| a.as_array()) else { return };
        let url = assets
            .iter()
            .find(|a| a.get("name").and_then(|n| n.as_str()) == Some(ASSET_SETUP))
            .and_then(|a| a.get("browser_download_url"))
            .and_then(|u| u.as_str())
            .map(str::to_string);
        let Some(url) = url else { return };
        if let Ok(mut i) = INFO.lock() {
            *i = Some(UpdateInfo { version: tag.to_string(), url });
        }
    });
}

/// Скачать установщик и тихо поставить. Когда готово — окну уйдёт WM_APP_UPDATE (1 — скачалось, 0 — ошибка).
pub fn start_apply(hwnd: isize) {
    let Some(info) = available() else { return };
    if DOWNLOADING.swap(true, Relaxed) {
        return;
    }
    DL_DONE.store(0, Relaxed);
    DL_TOTAL.store(0, Relaxed);
    if let Ok(mut m) = MSG.lock() {
        *m = None;
    }
    std::thread::spawn(move || {
        let tmp = std::env::temp_dir().join(format!("AutoClicker-Setup-{}.exe", info.version.trim_start_matches('v')));
        let mut ok = false;
        match net::download(&info.url, &tmp, |done, total| {
            DL_DONE.store(done, Relaxed);
            DL_TOTAL.store(total, Relaxed);
        }) {
            Ok(size) => {
                let mz = std::fs::File::open(&tmp)
                    .and_then(|mut f| {
                        use std::io::Read;
                        let mut b = [0u8; 2];
                        f.read_exact(&mut b)?;
                        Ok(b == *b"MZ")
                    })
                    .unwrap_or(false);
                if size > 1024 * 1024 && mz {
                    ok = true;
                } else {
                    set_msg("Скачанный файл повреждён — попробуй ещё раз.");
                }
            }
            Err(e) => set_msg(&format!("Не скачалось: {e}")),
        }
        DOWNLOADING.store(false, Relaxed);
        let launched = if ok { spawn_installer_and_watcher(&tmp) } else { false };
        unsafe {
            PostMessageW(hwnd as HWND, WM_APP_UPDATE, if launched { 1 } else { 0 }, 0);
        }
    });
}

/// Ставим тихо и просим систему запустить программу снова (когда всё поставится).
/// true — установщик запустился (можно выходить из программы).
fn spawn_installer_and_watcher(setup: &std::path::Path) -> bool {
    let spawned = std::process::Command::new(setup)
        .args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"])
        .spawn();
    let Ok(child) = spawned else {
        set_msg("Не вышло запустить установщик — открой скачанный файл вручную.");
        return false;
    };
    // сторож: дождётся закрытия установщика и запустит новую программу
    // (сначала — из папки установки; если её нет — ту, что запущена сейчас)
    let inst = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .map(|p| p.join("Programs").join("AutoClicker").join("AutoClicker.exe"));
    let cur = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("AutoClicker.exe"));
    let ps_q = |s: &str| s.replace('\'', "''");
    let target = match inst {
        Some(p) => format!(
            "$exe = '{}'; if (-not (Test-Path $exe)) {{ $exe = '{}' }}",
            ps_q(&p.to_string_lossy()),
            ps_q(&cur.to_string_lossy())
        ),
        None => format!("$exe = '{}'", ps_q(&cur.to_string_lossy())),
    };
    let cmd = format!(
        "$ErrorActionPreference='SilentlyContinue'; Wait-Process -Id {} -Timeout 900; {target}; Start-Process -FilePath $exe",
        child.id()
    );
    let _ = std::process::Command::new("powershell")
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &cmd])
        .spawn();
    true
}
