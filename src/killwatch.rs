//! «Следит ли он за мной?» — живой детектор убийств для помощника в углу.
//!
//! Раз в пару секунд, и только когда Roblox на экране и функция включена, делает маленький
//! снимок клиента игры (GDI `PrintWindow` с `PW_RENDERFULLCONTENT` — без хуков, без чтения памяти,
//! в игру ничего не встраивается) и спрашивает у ИИ (тот же провайдер/ключ, что в чате; без ключа —
//! бесплатные чат-модели с картинками) — «это моё убийство или нет». Ответ KILL → помощник
//! радуется и говорит фразу. Никакого влияния на FPS: снимок крошечный, ИИ вызывается не чаще
//! раза в ~2.5 с, всё в отдельном потоке, ошибка → просто молчим и ждём подольше.
//!
//! Честно: это эвристика по картинке, а не чтение игры — иногда ошибётся (и выключено по умолчанию).

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindow};

// в windows-sys 0.59 этой функции нет (есть только флаг PW_RENDERFULLCONTENT) — объявляем сами, как делает генератор bindings
#[link(name = "user32")]
extern "system" {
    fn PrintWindow(hwnd: HWND, hdc_blt: HDC, n_flags: u32) -> i32;
}

use crate::ai;

static ENABLED: AtomicBool = AtomicBool::new(false);
static TARGET: AtomicIsize = AtomicIsize::new(0);
static CFG: Mutex<Option<ai::Cfg>> = Mutex::new(None);
static STARTED: AtomicBool = AtomicBool::new(false);
static INFLIGHT: AtomicBool = AtomicBool::new(false);
static EVENTS: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// общее число замеченных убийств за время работы программы
static TOTAL: AtomicU64 = AtomicU64::new(0);
/// чтобы одна и та же строчка в ленте не засчиталась дважды (kill feed держится ~4–5 с)
static SUPPRESS_UNTIL: Mutex<Option<Instant>> = Mutex::new(None);

const KILL_SYS: &str = "Ты смотришь ОДИН кадр из игры Roblox (обычно шутер). Справа сверху обычно лента убийств. \
Надписи вроде «Eliminated», «+100», «Headshot», «Killed» — признак убийства; от первого лица с оружием в руках. \
Ответь РОВНО ОДНИМ словом: KILL — если игрок, который записывал/играет (от его лица), только что кого-то убил; \
DEATH — если убили его («You died», экран смерти); OTHER — во всех остальных случаях (включая чужие убийства в ленте, меню, загрузка). \
Только одно слово, без пояснений.";

const PHRASES: [&str; 8] = [
    "Ха! Есть!",
    "Чистый!",
    "Отличный выстрел!",
    "Ещё один на табло.",
    "Красиво зашёл.",
    "Кто следующий?",
    "Как по маслу.",
    "Так держать!",
];

/// Включить/выключить наблюдение. Поток живёт всегда (дёшев в ожидании).
pub fn set_enabled(on: bool) {
    ENABLED.store(on, Relaxed);
    ensure_thread();
}

/// Кого смотрим (окно Roblox). Можно звать каждый кадр — хранит только isize.
pub fn set_target(hwnd: isize) {
    TARGET.store(hwnd, Relaxed);
    ensure_thread();
}

/// Ключ/провайдер: обновляем только если реально сменился (иначе куча клонов впустую).
pub fn set_cfg(cfg: ai::Cfg) {
    if let Ok(mut g) = CFG.lock() {
        let same = g.as_ref().is_some_and(|c| {
            c.provider == cfg.provider && c.key == cfg.key && c.model == cfg.model && c.github_token == cfg.github_token
        });
        if !same {
            *g = Some(cfg);
        }
    }
    ensure_thread();
}

/// Сколько убийств замечено за эту сессию (для вкладки «Помощник»).
pub fn total() -> u64 {
    TOTAL.load(Relaxed)
}

/// Забрать фразы, которые помощник должен произнести (по одной на событие).
pub fn take_events() -> Vec<String> {
    EVENTS.lock().map(|mut e| std::mem::take(&mut *e)).unwrap_or_default()
}

fn ensure_thread() {
    if STARTED.swap(true, Relaxed) {
        return;
    }
    let _ = std::thread::Builder::new().name("killwatch".into()).spawn(watch_loop);
}

fn watch_loop() {
    let mut backoff_until = Instant::now();
    let mut phrase_i = 0usize;
    loop {
        std::thread::sleep(Duration::from_millis(700));
        if !ENABLED.load(Relaxed) {
            continue;
        }
        let now = Instant::now();
        if now < backoff_until || INFLIGHT.load(Relaxed) {
            continue;
        }
        let hwnd = TARGET.load(Relaxed);
        if hwnd == 0 {
            continue;
        }
        // игра должна быть на экране; чужие окна не трогаем
        let fg = unsafe { GetForegroundWindow() } as isize;
        let owner = unsafe { GetWindow(fg as HWND, 4 /* GW_OWNER */) } as isize;
        if fg != hwnd && owner != hwnd {
            continue;
        }
        // одна строка в ленте убийств живёт пару секунд — не считаем дважды
        if let Ok(mut s) = SUPPRESS_UNTIL.lock() {
            if let Some(u) = *s {
                if now < u {
                    continue;
                }
                *s = None;
            }
        }
        let cfg = match CFG.lock().ok().and_then(|g| g.clone()) {
            Some(c) => c,
            None => continue,
        };
        let Some(jpg) = grab_jpeg(hwnd) else {
            // чёрный кадр (эксклюзивный полноэкранный режим) — не мучаем ИИ, пробуем реже
            backoff_until = now + Duration::from_secs(6);
            continue;
        };
        INFLIGHT.store(true, Relaxed);
        let ans = ai::complete(&cfg, KILL_SYS, "Что на кадре? Ответь одним словом.", &[jpg], 8);
        INFLIGHT.store(false, Relaxed);
        match ans {
            Ok(t) => {
                let low = t.to_lowercase();
                if low.contains("kill") {
                    TOTAL.fetch_add(1, Relaxed);
                    let phrase = PHRASES[phrase_i % PHRASES.len()];
                    phrase_i = phrase_i.wrapping_add(1);
                    if let Ok(mut e) = EVENTS.lock() {
                        if e.len() < 3 {
                            e.push(phrase.to_string());
                        }
                    }
                    if let Ok(mut s) = SUPPRESS_UNTIL.lock() {
                        *s = Some(Instant::now() + Duration::from_secs(4));
                    }
                    backoff_until = Instant::now() + Duration::from_millis(1200);
                } else {
                    // не убийство — следующий взгляд через обычную паузу
                    backoff_until = Instant::now() + Duration::from_millis(1800);
                }
            }
            Err(_) => {
                // нет ключа/лимита/сети — тихо ждём подольше
                backoff_until = Instant::now() + Duration::from_secs(15);
            }
        }
    }
}

/// Клиент окна → маленький RGB-JPEG (PrintWindow; для D3D-окон просим полный рендер).
fn grab_jpeg(hwnd: isize) -> Option<Vec<u8>> {
    unsafe {
        let h = hwnd as HWND;
        let mut cr: RECT = std::mem::zeroed();
        if windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect(h, &mut cr) == 0 {
            return None;
        }
        let w = cr.right.max(1);
        let hgt = cr.bottom.max(1);
        if w < 32 || hgt < 32 {
            return None;
        }
        let dc = GetWindowDC(h);
        if dc.is_null() {
            return None;
        }
        let mem = CreateCompatibleDC(dc);
        let bmp = CreateCompatibleBitmap(dc, w, hgt);
        if mem.is_null() || bmp.is_null() {
            if !bmp.is_null() {
                DeleteObject(bmp);
            }
            if !mem.is_null() {
                DeleteDC(mem);
            }
            ReleaseDC(h, dc);
            return None;
        }
        let old = SelectObject(mem, bmp);
        let pw = PrintWindow(h, mem, 2 /* PW_RENDERFULLCONTENT */);
        let mut buf = vec![0u8; (w as usize) * (hgt as usize) * 4];
        let mut ok = pw != 0;
        if ok {
            let mut bi: BITMAPINFO = std::mem::zeroed();
            bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = w;
            bi.bmiHeader.biHeight = -hgt; // сверху вниз
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            bi.bmiHeader.biCompression = BI_RGB;
            let lines = GetDIBits(mem, bmp, 0, hgt as u32, buf.as_mut_ptr() as *mut _, &mut bi, DIB_RGB_COLORS);
            ok = lines != 0;
        }
        SelectObject(mem, old);
        DeleteObject(bmp);
        DeleteDC(mem);
        ReleaseDC(h, dc);
        if !ok {
            return None;
        }
        // чёрный кадр? (эксклюзивный полноэкранный режим — GDI ничего не видит)
        let mut sum: u64 = 0;
        let step = ((buf.len() / 4) / 4096).max(1);
        let mut n: u64 = 0;
        let mut i = 0;
        while i + 3 < buf.len() {
            sum += (buf[i] as u64 + buf[i + 1] as u64 + buf[i + 2] as u64) / 3;
            n += 1;
            i += step * 4;
        }
        if n > 0 && sum / n < 6 {
            return None; // почти чёрный — бесполезно слать ИИ
        }
        // уменьшаем до 560 px по ширине (усреднение по блоку — чтобы лента убийств осталась читаемой)
        let maxw = 560usize;
        let (sw, sh) = (w as usize, hgt as usize);
        let (dw, dh) = if sw > maxw {
            (maxw, ((hgt as usize) * maxw / sw).max(1))
        } else {
            (sw, sh)
        };
        let mut rgb = Vec::with_capacity(dw * dh * 3);
        for dy in 0..dh {
            let y0 = dy * sh / dh;
            let y1 = (((dy + 1) * sh / dh).max(y0 + 1)).min(sh);
            for dx in 0..dw {
                let x0 = dx * sw / dw;
                let x1 = (((dx + 1) * sw / dw).max(x0 + 1)).min(sw);
                let (mut r, mut g, mut b, mut cnt) = (0u64, 0u64, 0u64, 0u64);
                for yy in y0..y1 {
                    let row = yy * sw;
                    for xx in x0..x1 {
                        let p = (row + xx) * 4;
                        b += buf[p] as u64;
                        g += buf[p + 1] as u64;
                        r += buf[p + 2] as u64;
                        cnt += 1;
                    }
                }
                let c = cnt.max(1);
                rgb.extend_from_slice(&[(r / c) as u8, (g / c) as u8, (b / c) as u8]);
            }
        }
        let mut out = Vec::new();
        jpeg_encoder::Encoder::new(&mut out, 72)
            .encode(&rgb, dw as u16, dh as u16, jpeg_encoder::ColorType::Rgb)
            .ok()?;
        Some(out)
    }
}
