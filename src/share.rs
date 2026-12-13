//! «Поделиться»: запись — в YouTube, TikTok, Medal, Discord/Telegram.
//! Честно и без паролей: программа не входит в твои аккаунты. Она открывает страницу загрузки
//! (или приложение Medal), выделяет файл в Проводнике (перетащить в окно) и кладёт сам файл в буфер
//! обмена — в Discord и Telegram его можно просто вставить Ctrl+V. Для TikTok и Shorts есть копия 9:16.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::Mutex;

pub const YOUTUBE_UPLOAD: &str = "https://www.youtube.com/upload";
pub const TIKTOK_UPLOAD: &str = "https://www.tiktok.com/tiktokstudio/upload";
pub const MEDAL_DOWNLOAD: &str = "https://medal.tv/download";

/// Прочитать текст из буфера обмена (CF_UNICODETEXT), если он там есть.
pub fn clipboard_text(owner: isize) -> Option<String> {
    use windows_sys::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard};
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    const CF_UNICODETEXT: u32 = 13;
    unsafe {
        let mut opened = false;
        for _ in 0..5 {
            if OpenClipboard(owner as _) != 0 {
                opened = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        if !opened {
            return None;
        }
        if IsClipboardFormatAvailable(CF_UNICODETEXT) == 0 {
            CloseClipboard();
            return None;
        }
        let h = GetClipboardData(CF_UNICODETEXT);
        if h.is_null() {
            CloseClipboard();
            return None;
        }
        let p = GlobalLock(h) as *const u16;
        if p.is_null() {
            CloseClipboard();
            return None;
        }
        let max = (GlobalSize(h) / 2).min(100_000);
        let mut len = 0usize;
        while len < max && *p.add(len) != 0 {
            len += 1;
        }
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
        GlobalUnlock(h);
        CloseClipboard();
        Some(s)
    }
}

/// Положить файл в буфер обмена как файл (как «Копировать» в Проводнике): Ctrl+V в Discord,
/// Telegram, WhatsApp, в папку — вставит сам ролик.
pub fn copy_file(owner: isize, p: &Path) -> bool {
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
    };
    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    const CF_HDROP: u32 = 15;
    let path: Vec<u16> = p.as_os_str().to_string_lossy().encode_utf16().collect();
    // DROPFILES (20 байт): pFiles = 20, pt = 0,0, fNC = 0, fWide = 1; дальше путь и два нуля
    let mut data: Vec<u8> = Vec::with_capacity(20 + (path.len() + 2) * 2);
    for v in [20u32, 0, 0, 0, 1] {
        data.extend_from_slice(&v.to_le_bytes());
    }
    for c in path.iter().chain([0u16, 0u16].iter()) {
        data.extend_from_slice(&c.to_le_bytes());
    }
    unsafe {
        let mut opened = false;
        for _ in 0..10 {
            if OpenClipboard(owner as _) != 0 {
                opened = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
        if !opened {
            return false;
        }
        EmptyClipboard();
        let put = |bytes: &[u8], fmt: u32| -> bool {
            let h = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
            if h.is_null() {
                return false;
            }
            let dst = GlobalLock(h) as *mut u8;
            if dst.is_null() {
                GlobalFree(h);
                return false;
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), dst, bytes.len());
            GlobalUnlock(h);
            if SetClipboardData(fmt, h as _).is_null() {
                GlobalFree(h);
                return false;
            }
            true
        };
        let ok = put(&data, CF_HDROP);
        // «копировать», а не «вырезать» — Проводник при вставке не удалит оригинал
        let name: Vec<u16> = "Preferred DropEffect\0".encode_utf16().collect();
        let fmt = RegisterClipboardFormatW(name.as_ptr());
        if fmt != 0 {
            put(&1u32.to_le_bytes(), fmt);
        }
        CloseClipboard();
        ok
    }
}

/// Приложение Medal на этом ПК (обычно %LOCALAPPDATA%\Medal).
pub fn medal_exe() -> Option<PathBuf> {
    let base = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Medal");
    let root = base.join("Medal.exe");
    if root.exists() {
        return Some(root);
    }
    // установка Squirrel: app-4.x.y\Medal.exe — берём самую новую
    let mut apps: Vec<PathBuf> = std::fs::read_dir(&base)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("app-")) && p.join("Medal.exe").exists())
        .collect();
    apps.sort();
    apps.pop().map(|d| d.join("Medal.exe"))
}

// ---------- копия 9:16 для TikTok / Shorts ----------

static VBUSY: AtomicBool = AtomicBool::new(false);
static VPROG: AtomicU32 = AtomicU32::new(0);
static VDONE: Mutex<Option<Result<PathBuf, String>>> = Mutex::new(None);

pub fn vertical_busy() -> bool {
    VBUSY.load(Relaxed)
}

/// Ход в процентах (0–100).
pub fn vertical_progress() -> u32 {
    VPROG.load(Relaxed)
}

pub fn take_vertical() -> Option<Result<PathBuf, String>> {
    VDONE.lock().ok().and_then(|mut g| g.take())
}

fn vertical_path(p: &Path) -> PathBuf {
    let dir = p.parent().map(Path::to_path_buf).unwrap_or_default();
    let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Ролик".into());
    let mut n = 1;
    loop {
        let name = if n == 1 { format!("{stem} — вертикально.mp4") } else { format!("{stem} — вертикально {n}.mp4") };
        let out = dir.join(name);
        if !out.exists() {
            return out;
        }
        n += 1;
    }
}

/// Сделать копию 1080×1920: игра целиком посередине, сверху и снизу — она же, размытая
/// (так выглядят игровые TikTok и Shorts, ничего не обрезано).
pub fn start_vertical(p: PathBuf) {
    if VBUSY.swap(true, Relaxed) {
        return;
    }
    VPROG.store(0, Relaxed);
    std::thread::spawn(move || {
        let res = (|| -> Result<PathBuf, String> {
            let ff = crate::ffmpeg::ensure().map_err(|e| format!("Не скачался FFmpeg (нужен для 9:16): {e}"))?;
            let total = crate::ffmpeg::duration(&ff, &p).unwrap_or(30.0);
            let out = vertical_path(&p);
            let vf = "[0:v]split=2[a][b];\
                      [a]scale=1080:1920:force_original_aspect_ratio=increase,crop=1080:1920,gblur=sigma=28,eq=brightness=-0.06[bg];\
                      [b]scale=1080:-2:flags=lanczos[fg];\
                      [bg][fg]overlay=(W-w)/2:(H-h)/2,format=yuv420p[v]";
            let args: Vec<String> = [
                "-i",
                &p.to_string_lossy(),
                "-filter_complex",
                vf,
                "-map",
                "[v]",
                "-map",
                "0:a?",
                "-c:v",
                "libx264",
                "-preset",
                "veryfast",
                "-crf",
                "20",
                "-c:a",
                "aac",
                "-b:a",
                "160k",
                "-movflags",
                "+faststart",
                &out.to_string_lossy(),
            ]
            .iter()
            .map(|s| s.to_string())
            .collect();
            crate::ffmpeg::run(&ff, &args, total, |f| VPROG.store((f * 100.0) as u32, Relaxed)).inspect_err(|_| {
                let _ = std::fs::remove_file(&out);
            })?;
            crate::rec::carry_marks(&[(p.clone(), 0.0, total)], &out);
            Ok(out)
        })();
        crate::trace(&format!("share: 9:16 {:?}", res.as_ref().map(|p| p.display().to_string())));
        if let Ok(mut g) = VDONE.lock() {
            *g = Some(res);
        }
        VBUSY.store(false, Relaxed);
    });
}

/// Положить текст в буфер обмена (CF_UNICODETEXT) — для «Копировать код» в чате с ИИ.
pub fn copy_text(owner: isize, s: &str) -> bool {
    use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    const CF_UNICODETEXT: u32 = 13;
    let text: Vec<u16> = s.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = (text.len() * 2) as usize;
    unsafe {
        let mut opened = false;
        for _ in 0..10 {
            if OpenClipboard(owner as _) != 0 {
                opened = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
        if !opened {
            return false;
        }
        EmptyClipboard();
        let h = GlobalAlloc(GMEM_MOVEABLE, bytes);
        if h.is_null() {
            CloseClipboard();
            return false;
        }
        let dst = GlobalLock(h) as *mut u16;
        if dst.is_null() {
            GlobalFree(h);
            CloseClipboard();
            return false;
        }
        std::ptr::copy_nonoverlapping(text.as_ptr(), dst, text.len());
        GlobalUnlock(h);
        let ok = !SetClipboardData(CF_UNICODETEXT, h as _).is_null();
        if !ok {
            GlobalFree(h);
        }
        CloseClipboard();
        ok
    }
}
