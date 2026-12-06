//! Запись игры и скриншоты — тем же способом, что Xbox Game Bar и OBS «Захват окна»:
//! Windows Graphics Capture берёт готовую картинку окна у Windows (в игру ничего не внедряем,
//! бана нет), видео сжимает аппаратный кодировщик видеокарты (H.264 в MP4), звук — то, что
//! слышно в колонках (WASAPI loopback). Скины, текстуры, небо — всё, что видно на экране.

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows_capture::capture::{CaptureControl, Context, GraphicsCaptureApiHandler};
use windows_capture::encoder::{
    AudioSettingsBuilder, ContainerSettingsBuilder, VideoEncoder, VideoSettingsBuilder, VideoSettingsSubType,
};
use windows_capture::frame::Frame;
use windows_capture::graphics_capture_api::InternalCaptureControl;
use windows_capture::settings::{
    ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings, MinimumUpdateIntervalSettings,
    SecondaryWindowSettings, Settings,
};
use windows_capture::window::Window;

use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClientRect, GetWindow, GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible,
    PostMessageW, GW_OWNER,
};

/// Сообщение главному окну: запись/скриншот закончились (текст — в `take_events`).
pub const WM_APP_REC: u32 = 0x8000 + 30;

/// Высота верхней панели Roblox (кнопки меню, чат) при 100 % масштабе.
pub const RBX_TOPBAR: u32 = 58;

#[derive(Clone, Copy, Debug)]
pub struct Opts {
    /// не рисовать курсор мыши
    pub hide_cursor: bool,
    /// срезать верхнюю панель Roblox
    pub crop_top: bool,
    /// кадров в секунду (30 или 60)
    pub fps: u32,
    /// 0 — обычное, 1 — высокое, 2 — максимум
    pub quality: u8,
    /// писать звук компьютера
    pub audio: bool,
}

/// Событие для окна программы.
pub enum Event {
    /// запись сохранена (путь, длительность в секундах)
    Saved(PathBuf, u64),
    /// запись правда пошла (кодировщик готов, окно присылает кадры) — окно игры для рамки
    Started(isize),
    /// скриншот сохранён (+ маленькая картинка для всплывашки)
    Shot(PathBuf, crate::gfx::Img),
    /// что-то не вышло (текст для человека)
    Failed(String),
}

static NOTIFY: AtomicIsize = AtomicIsize::new(0);
static EVENTS: Mutex<Vec<Event>> = Mutex::new(Vec::new());
static SESSION: Mutex<Option<Session>> = Mutex::new(None);
/// идёт сохранение (финал MP4) — новую запись пока не начинаем
static FINISHING: AtomicBool = AtomicBool::new(false);
/// запись запускается (кодировщик готовится в фоне)
static STARTING: AtomicBool = AtomicBool::new(false);
/// пока запускалась — уже попросили остановить
static STOP_REQ: AtomicBool = AtomicBool::new(false);

// ---------- отметки для ИИ-монтажа: когда игрок стрелял и целился ----------
// Время считаем от первого кадра видео (0 — начало ролика). Сам хук мыши только кладёт отметку
// (try_lock — никогда не ждёт), файл пишется после сохранения записи.

/// ЛКМ в игре (выстрел)
pub const MARK_SHOT: u8 = 1;
/// ПКМ в игре (прицеливание / прицел снайперки)
pub const MARK_AIM: u8 = 2;
static MARK_T0: Mutex<Option<Instant>> = Mutex::new(None);
static MARK_HWND: AtomicIsize = AtomicIsize::new(0);
static MARKS: Mutex<Vec<(f32, u8)>> = Mutex::new(Vec::new());

/// Вызывается из хука мыши: игрок нажал кнопку. Учитываем, только если идёт запись и активно окно игры.
pub fn mark(kind: u8) {
    let h = MARK_HWND.load(Relaxed);
    if h == 0 {
        return;
    }
    let fg = unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow() } as isize;
    if fg != h {
        return;
    }
    let Ok(t0) = MARK_T0.try_lock() else { return };
    let Some(t0) = *t0 else { return };
    if let Ok(mut m) = MARKS.try_lock() {
        if m.len() < 50_000 {
            m.push((t0.elapsed().as_secs_f32(), kind));
        }
    }
}

/// Где лежат отметки записи: %APPDATA%\AutoClicker\marks\<имя файла>.txt (рядом с видео ничего лишнего).
fn marks_path(video: &Path) -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA")?;
    let name = video.file_name()?.to_string_lossy().into_owned();
    Some(PathBuf::from(base).join("AutoClicker").join("marks").join(format!("{name}.txt")))
}

fn save_marks(video: &Path, marks: &[(f32, u8)]) {
    let Some(p) = marks_path(video) else { return };
    if marks.is_empty() {
        return;
    }
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let mut t = String::with_capacity(marks.len() * 10);
    for (s, k) in marks {
        t += &format!("{s:.3} {k}\n");
    }
    let _ = std::fs::write(p, t);
}

/// Отметки записи (секунда от начала видео, вид): выстрелы и прицеливания. Пусто — запись старая/без мыши.
pub fn load_marks(video: &Path) -> Vec<(f64, u8)> {
    let Some(p) = marks_path(video) else { return Vec::new() };
    let Ok(t) = std::fs::read_to_string(p) else { return Vec::new() };
    t.lines()
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            let s: f64 = it.next()?.parse().ok()?;
            let k: u8 = it.next()?.parse().ok()?;
            Some((s, k))
        })
        .collect()
}

/// Перенести отметки в новый файл из кусков записей (обрезка / склейка): (запись, начало, конец) по порядку, секунды.
pub fn carry_marks(parts: &[(PathBuf, f64, f64)], out: &Path) {
    let mut v: Vec<(f32, u8)> = Vec::new();
    let mut off = 0.0;
    for (p, a, b) in parts {
        for (t, k) in load_marks(p) {
            if t >= *a && t < *b {
                v.push(((off + t - a) as f32, k));
            }
        }
        off += b - a;
    }
    save_marks(out, &v);
}

pub fn set_notify(hwnd: isize) {
    NOTIFY.store(hwnd, Relaxed);
}

fn push(e: Event) {
    if let Ok(mut v) = EVENTS.lock() {
        v.push(e);
    }
    let h = NOTIFY.load(Relaxed);
    if h != 0 {
        unsafe {
            PostMessageW(h as HWND, WM_APP_REC, 0, 0);
        }
    }
}

pub fn take_events() -> Vec<Event> {
    EVENTS.lock().map(|mut v| std::mem::take(&mut *v)).unwrap_or_default()
}

/// Папка «Видео\AutoClicker».
pub fn out_dir() -> PathBuf {
    let base = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("C:\\"));
    let videos = base.join("Videos");
    let v = if videos.is_dir() { videos } else { base };
    v.join("AutoClicker")
}

fn stamp() -> String {
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;
    let t = unsafe {
        let mut t = std::mem::zeroed();
        GetLocalTime(&mut t);
        t
    };
    format!("{:04}-{:02}-{:02} {:02}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

fn new_path(prefix: &str, ext: &str) -> Result<PathBuf, String> {
    let dir = out_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("Не получилось создать папку {}: {e}", dir.display()))?;
    let base = format!("{prefix} {}", stamp());
    let mut p = dir.join(format!("{base}.{ext}"));
    let mut n = 2;
    while p.exists() {
        p = dir.join(format!("{base} ({n}).{ext}"));
        n += 1;
    }
    Ok(p)
}

// ---------------- окно игры ----------------

/// Главное видимое окно процесса (самое большое).
pub fn window_of(pid: u32) -> Option<isize> {
    struct Find {
        pid: u32,
        best: isize,
        area: i64,
    }
    unsafe extern "system" fn cb(h: HWND, lp: isize) -> i32 {
        let f = &mut *(lp as *mut Find);
        let mut p = 0u32;
        GetWindowThreadProcessId(h, &mut p);
        if p == f.pid && IsWindowVisible(h) != 0 && GetWindow(h, GW_OWNER).is_null() {
            let mut r: RECT = std::mem::zeroed();
            GetClientRect(h, &mut r);
            let a = (r.right as i64) * (r.bottom as i64);
            if a > f.area {
                f.area = a;
                f.best = h as isize;
            }
        }
        1
    }
    if pid == 0 {
        return None;
    }
    let mut f = Find { pid, best: 0, area: 0 };
    unsafe {
        EnumWindows(Some(cb), &mut f as *mut Find as isize);
    }
    (f.best != 0).then_some(f.best)
}

/// Окно Roblox по классу окна (на случай, если процесс игры не определился — например, Roblox из Microsoft Store).
pub fn find_roblox() -> Option<isize> {
    let class: Vec<u16> = "WINDOWSCLIENT\0".encode_utf16().collect();
    let h = unsafe { windows_sys::Win32::UI::WindowsAndMessaging::FindWindowW(class.as_ptr(), std::ptr::null()) };
    (!h.is_null()).then_some(h as isize)
}

/// Где внутри захваченного кадра окна лежит картинка игры (без рамки и заголовка Windows,
/// по желанию — без верхней панели Roblox). x, y, ширина, высота — чётные, в пикселях кадра.
fn client_box(hwnd: isize, fw: u32, fh: u32, crop_top: bool) -> (u32, u32, u32, u32) {
    unsafe {
        let h = hwnd as HWND;
        let mut wr: RECT = std::mem::zeroed();
        let ok = DwmGetWindowAttribute(
            h,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            &mut wr as *mut RECT as *mut c_void,
            std::mem::size_of::<RECT>() as u32,
        ) >= 0;
        let mut cr: RECT = std::mem::zeroed();
        GetClientRect(h, &mut cr);
        let mut pt = POINT { x: 0, y: 0 };
        ClientToScreen(h, &mut pt);
        let (x, mut y) = if ok { ((pt.x - wr.left).max(0) as u32, (pt.y - wr.top).max(0) as u32) } else { (0, 0) };
        let w = (cr.right.max(0) as u32).min(fw.saturating_sub(x));
        let mut hh = (cr.bottom.max(0) as u32).min(fh.saturating_sub(y));
        if crop_top {
            let dpi = GetDpiForWindow(h).max(96);
            let t = (RBX_TOPBAR * dpi / 96).min(hh / 3);
            y += t;
            hh -= t;
        }
        if w < 16 || hh < 16 {
            return (0, 0, fw & !1, fh & !1);
        }
        (x, y, w & !1, hh & !1)
    }
}

// ---------------- захват ----------------

struct Shared {
    hwnd: isize,
    opts: Opts,
    enc: Mutex<Option<VideoEncoder>>,
    /// сделать скриншот со следующего кадра
    shot: AtomicBool,
    frames: AtomicU64,
    /// кадры, пропущенные потому, что кодировщик не успевал (для диагностики)
    skipped: AtomicU64,
    stop_audio: AtomicBool,
    err: Mutex<Option<String>>,
}

struct Handler {
    sh: Arc<Shared>,
    one_shot: bool,
    period: i64,
    next_ts: Option<i64>,
}

impl GraphicsCaptureApiHandler for Handler {
    type Flags = (Arc<Shared>, bool);
    type Error = String;

    fn new(ctx: Context<Self::Flags>) -> Result<Self, Self::Error> {
        let (sh, one_shot) = ctx.flags;
        let period = 10_000_000 / sh.opts.fps.clamp(10, 120) as i64;
        Ok(Self { sh, one_shot, period, next_ts: None })
    }

    fn on_frame_arrived(&mut self, frame: &mut Frame, control: InternalCaptureControl) -> Result<(), Self::Error> {
        let (x, y, w, h) = client_box(self.sh.hwnd, frame.width(), frame.height(), self.sh.opts.crop_top);
        if self.one_shot || self.sh.shot.swap(false, Relaxed) {
            let grabbed = match frame.buffer_crop(x, y, x + w, y + h) {
                Ok(fb) => {
                    let (bw, bh) = (fb.width(), fb.height());
                    let mut tmp = Vec::new();
                    let px = fb.as_nopadding_buffer(&mut tmp).to_vec();
                    Some((px, bw, bh))
                }
                Err(e) => {
                    push(Event::Failed(format!("Не получилось взять кадр: {e}")));
                    None
                }
            };
            if let Some((px, bw, bh)) = grabbed {
                std::thread::spawn(move || save_png(px, bw, bh));
            }
            if self.one_shot {
                control.stop();
                return Ok(());
            }
        }

        let mut g = self.sh.enc.lock().map_err(|_| "encoder lock".to_string())?;
        if let Some(enc) = g.as_mut() {
            // кодировщик ещё разгоняется или не успевает — кадр пропускаем, а не копим
            // (иначе начало видео «тупит»: кадры перезаписывались, пока он стартовал)
            if !enc.ready() || enc.queued() >= 4 {
                if enc.ready() {
                    self.sh.skipped.fetch_add(1, Relaxed);
                }
                return Ok(());
            }
            // ровный темп: лишние кадры (игра быстрее, чем нужно) пропускаем
            let ts = frame.timestamp().map_err(|e| e.to_string())?.Duration;
            if let Some(next) = self.next_ts {
                if ts < next - self.period / 4 {
                    return Ok(());
                }
                self.next_ts = Some(if ts > next + self.period * 4 { ts + self.period } else { next + self.period });
            } else {
                self.next_ts = Some(ts + self.period);
            }
            enc.set_crop(x, y);
            enc.set_cfr(self.period);
            if let Err(e) = enc.send_frame(frame) {
                let msg = format!("Кодировщик видео остановился: {e}");
                if let Ok(mut er) = self.sh.err.lock() {
                    *er = Some(msg.clone());
                }
                return Err(msg);
            }
            if self.sh.frames.fetch_add(1, Relaxed) == 0 {
                // первый кадр видео — от него считаем время отметок (выстрелов)
                if let Ok(mut m) = MARKS.lock() {
                    m.clear();
                }
                if let Ok(mut t) = MARK_T0.lock() {
                    *t = Some(Instant::now());
                }
                MARK_HWND.store(self.sh.hwnd, Relaxed);
                push(Event::Started(self.sh.hwnd));
            }
        }
        Ok(())
    }

    fn on_closed(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }
}

fn save_png(bgra: Vec<u8>, w: u32, h: u32) {
    let mut thumb = crate::gfx::Img::default();
    let res = (|| -> Result<PathBuf, String> {
        let p = new_path("Скриншот", "png")?;
        let mut rgba = bgra;
        for c in rgba.chunks_exact_mut(4) {
            c.swap(0, 2);
            c[3] = 255;
        }
        // маленькая копия для всплывашки (берём каждый n-й пиксель — быстро)
        let n = ((w / 360).max(h / 220)).max(1) as usize;
        let (tw, th) = (w as usize / n, h as usize / n);
        if tw > 0 && th > 0 {
            let mut px = Vec::with_capacity(tw * th);
            for y in 0..th {
                for x in 0..tw {
                    let i = ((y * n) * w as usize + x * n) * 4;
                    px.push(0xFF00_0000 | (rgba[i + 2] as u32) << 16 | (rgba[i + 1] as u32) << 8 | rgba[i] as u32);
                }
            }
            thumb = crate::gfx::Img { w: tw as i32, h: th as i32, px };
        }
        let f = std::fs::File::create(&p).map_err(|e| format!("Не получилось сохранить скриншот: {e}"))?;
        let mut enc = png::Encoder::new(std::io::BufWriter::new(f), w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Fast);
        let mut wr = enc.write_header().map_err(|e| e.to_string())?;
        wr.write_image_data(&rgba).map_err(|e| e.to_string())?;
        Ok(p)
    })();
    push(match res {
        Ok(p) => Event::Shot(p, thumb),
        Err(e) => Event::Failed(e),
    });
}

type Control = CaptureControl<Handler, String>;

fn start_capture(hwnd: isize, sh: Arc<Shared>, one_shot: bool) -> Result<Control, String> {
    let cursor = if sh.opts.hide_cursor { CursorCaptureSettings::WithoutCursor } else { CursorCaptureSettings::WithCursor };
    let mut last = String::new();
    // жёлтую рамку и курсор умеют выключать не все Windows — тогда пробуем попроще
    // Windows 11 умеет сама присылать кадры не чаще нужного — меньше работы видеокарте во время игры
    let paced = if one_shot {
        MinimumUpdateIntervalSettings::Default
    } else {
        MinimumUpdateIntervalSettings::Custom(Duration::from_micros(1_000_000 / sh.opts.fps.clamp(10, 120) as u64 - 500))
    };
    for (border, cur, iv) in [
        (DrawBorderSettings::WithoutBorder, cursor, paced),
        (DrawBorderSettings::WithoutBorder, cursor, MinimumUpdateIntervalSettings::Default),
        (DrawBorderSettings::Default, cursor, MinimumUpdateIntervalSettings::Default),
        (DrawBorderSettings::Default, CursorCaptureSettings::Default, MinimumUpdateIntervalSettings::Default),
    ] {
        let settings = Settings::new(
            Window::from_raw_hwnd(hwnd as *mut c_void),
            cur,
            border,
            SecondaryWindowSettings::Default,
            iv,
            DirtyRegionSettings::Default,
            ColorFormat::Bgra8,
            (sh.clone(), one_shot),
        );
        match Handler::start_free_threaded(settings) {
            Ok(c) => return Ok(c),
            Err(e) => last = e.to_string(),
        }
    }
    Err(format!("Windows не дала захватить окно ({last}). Нужна Windows 10 версии 1903 или новее"))
}

struct Session {
    control: Option<Control>,
    sh: Arc<Shared>,
    path: PathBuf,
    started: Instant,
    audio: Option<std::thread::JoinHandle<()>>,
}

pub fn recording() -> bool {
    STARTING.load(Relaxed) || SESSION.lock().map(|s| s.is_some()).unwrap_or(false)
}

/// Запись запускается (ещё нет кадров).
pub fn starting() -> bool {
    STARTING.load(Relaxed)
}

pub fn finishing() -> bool {
    FINISHING.load(Relaxed)
}

/// Сколько секунд идёт запись.
pub fn elapsed() -> Option<u64> {
    SESSION.lock().ok()?.as_ref().map(|s| s.started.elapsed().as_secs())
}

fn check_window(hwnd: isize) -> Result<(), String> {
    unsafe {
        if hwnd == 0 || IsWindow(hwnd as HWND) == 0 {
            return Err("Не нашёл окно игры. Запусти игру (или нажми горячую клавишу прямо в игре)".into());
        }
        if IsIconic(hwnd as HWND) != 0 {
            return Err("Окно игры свёрнуто — разверни его".into());
        }
    }
    Ok(())
}

/// Начать запись окна. Кодировщик готовится в фоне (окно программы и игра не подвисают);
/// когда пойдут кадры — придёт `Event::Started`, если не вышло — `Event::Failed`.
pub fn start(hwnd: isize, opts: Opts) -> Result<(), String> {
    if recording() {
        return Err("Запись уже идёт".into());
    }
    if finishing() {
        return Err("Подожди секунду — сохраняю прошлую запись".into());
    }
    check_window(hwnd)?;
    STARTING.store(true, Relaxed);
    STOP_REQ.store(false, Relaxed);
    std::thread::spawn(move || {
        let res = begin(hwnd, opts);
        let stop_now = STOP_REQ.swap(false, Relaxed);
        match res {
            Ok(sess) => {
                if let Ok(mut g) = SESSION.lock() {
                    *g = Some(sess);
                }
                STARTING.store(false, Relaxed);
                if stop_now {
                    stop();
                }
            }
            Err(e) => {
                STARTING.store(false, Relaxed);
                push(Event::Failed(e));
            }
        }
    });
    Ok(())
}

fn begin(hwnd: isize, opts: Opts) -> Result<Session, String> {
    unsafe {
        // кодировщик и захват — не важнее игры
        use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
    let (w, h) = unsafe {
        let mut cr: RECT = std::mem::zeroed();
        GetClientRect(hwnd as HWND, &mut cr);
        let ch = cr.bottom.max(0) as u32;
        let top = if opts.crop_top { (RBX_TOPBAR * GetDpiForWindow(hwnd as HWND).max(96) / 96).min(ch / 3) } else { 0 };
        ((cr.right.max(0) as u32) & !1, (ch - top) & !1)
    };
    let (w, h) = (w.clamp(16, 7680), h.clamp(16, 4320));
    let fps = opts.fps.clamp(10, 120);
    let k = match opts.quality {
        0 => 0.07,
        1 => 0.14,
        _ => 0.24,
    };
    let bitrate = ((w as f64 * h as f64 * fps as f64 * k) as u32).clamp(4_000_000, 80_000_000);
    let path = new_path("Roblox", "mp4")?;
    let make = |audio: bool| {
        VideoEncoder::new(
            VideoSettingsBuilder::new(w, h).sub_type(VideoSettingsSubType::H264).bitrate(bitrate).frame_rate(fps),
            if audio { AudioSettingsBuilder::default() } else { AudioSettingsBuilder::default().disabled(true) },
            ContainerSettingsBuilder::default(),
            &path,
        )
    };
    let (enc, audio) = match make(opts.audio) {
        Ok(e) => (e, opts.audio),
        Err(_) if opts.audio => (make(false).map_err(|e| format!("Видеокодировщик Windows не запустился: {e}"))?, false),
        Err(e) => {
            let _ = std::fs::remove_file(&path);
            return Err(format!("Видеокодировщик Windows не запустился: {e}"));
        }
    };
    let sh = Arc::new(Shared {
        hwnd,
        opts: Opts { audio, ..opts },
        enc: Mutex::new(Some(enc)),
        shot: AtomicBool::new(false),
        frames: AtomicU64::new(0),
        skipped: AtomicU64::new(0),
        stop_audio: AtomicBool::new(false),
        err: Mutex::new(None),
    });
    let control = match start_capture(hwnd, sh.clone(), false) {
        Ok(c) => c,
        Err(e) => {
            drop(sh.enc.lock().ok().and_then(|mut g| g.take()));
            let _ = std::fs::remove_file(&path);
            return Err(e);
        }
    };
    let audio_th = audio.then(|| {
        let s = sh.clone();
        std::thread::spawn(move || audio_loop(&s))
    });
    Ok(Session { control: Some(control), sh, path, started: Instant::now(), audio: audio_th })
}

/// Остановить запись (файл дописывается в фоне, потом придёт событие).
pub fn stop() {
    if STARTING.load(Relaxed) {
        STOP_REQ.store(true, Relaxed);
        return;
    }
    let Some(mut s) = SESSION.lock().ok().and_then(|mut g| g.take()) else { return };
    FINISHING.store(true, Relaxed);
    MARK_HWND.store(0, Relaxed);
    if let Ok(mut t) = MARK_T0.lock() {
        *t = None;
    }
    let marks = MARKS.lock().map(|mut m| std::mem::take(&mut *m)).unwrap_or_default();
    std::thread::spawn(move || {
        let secs = s.started.elapsed().as_secs();
        s.sh.stop_audio.store(true, Relaxed);
        if let Some(t) = s.audio.take() {
            let _ = t.join();
        }
        let cap_err = s.control.take().and_then(|c| c.stop().err().map(|e| e.to_string()));
        let enc = s.sh.enc.lock().ok().and_then(|mut g| g.take());
        let dropped = enc.as_ref().map_or(0, |e| e.dropped());
        let fin = enc.map(|e| e.finish().map_err(|e| e.to_string())).unwrap_or(Ok(()));
        let frames = s.sh.frames.load(Relaxed);
        crate::trace(&format!(
            "rec: {secs} с, кадров {frames} (~{:.1}/с), пропущено — кодировщик занят: {}, все кадры в работе: {dropped}",
            frames as f64 / s.started.elapsed().as_secs_f64().max(0.1),
            s.sh.skipped.load(Relaxed)
        ));
        let ev = if frames == 0 {
            let _ = std::fs::remove_file(&s.path);
            let why = s.sh.err.lock().ok().and_then(|g| g.clone()).or(cap_err).unwrap_or_else(|| {
                "запись не успела начаться (окно свёрнуто, закрыто или остановили сразу)".into()
            });
            Event::Failed(format!("Не записалось: {why}"))
        } else if let Err(e) = fin {
            Event::Failed(format!("Не получилось дописать файл: {e}"))
        } else {
            save_marks(&s.path, &marks);
            Event::Saved(s.path.clone(), secs)
        };
        FINISHING.store(false, Relaxed);
        push(ev);
    });
}

/// Вызывать раз в ~100 мс: если окно игры закрылось — запись сама сохраняется.
pub fn poll() {
    let done = SESSION
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|s| s.control.as_ref().is_none_or(|c| c.is_finished())))
        .unwrap_or(false);
    if done {
        stop();
    }
}

/// Скриншот окна. Во время записи — кадр из записи, иначе — короткий захват одного кадра.
pub fn screenshot(hwnd: isize, opts: Opts) -> Result<(), String> {
    if let Ok(g) = SESSION.lock() {
        if let Some(s) = g.as_ref() {
            s.sh.shot.store(true, Relaxed);
            return Ok(());
        }
    }
    check_window(hwnd)?;
    let sh = Arc::new(Shared {
        hwnd,
        opts,
        enc: Mutex::new(None),
        shot: AtomicBool::new(true),
        frames: AtomicU64::new(0),
        skipped: AtomicU64::new(0),
        stop_audio: AtomicBool::new(true),
        err: Mutex::new(None),
    });
    let control = start_capture(hwnd, sh, true)?;
    std::thread::spawn(move || {
        let t0 = Instant::now();
        while !control.is_finished() && t0.elapsed() < Duration::from_secs(3) {
            std::thread::sleep(Duration::from_millis(20));
        }
        if control.is_finished() {
            let _ = control.wait();
        } else {
            let _ = control.stop();
            push(Event::Failed("Окно игры не прислало кадр — оно свёрнуто или закрыто?".into()));
        }
    });
    Ok(())
}

// ---------------- звук (то, что слышно в колонках) ----------------

/// 48 кГц, стерео, 16 бит — как ждёт кодировщик (AAC).
const OUT_RATE: f64 = 48_000.0;

fn send_audio(sh: &Shared, out: &mut Vec<i16>, sent: &mut u64) {
    if out.is_empty() {
        return;
    }
    let bytes: Vec<u8> = out.iter().flat_map(|s| s.to_le_bytes()).collect();
    if let Ok(mut g) = sh.enc.lock() {
        if let Some(enc) = g.as_mut() {
            let _ = enc.send_audio_buffer(&bytes, 0);
        }
    }
    *sent += out.len() as u64 / 2;
    out.clear();
}

/// Добить тишиной до текущего времени (когда ничего не играет, Windows не присылает звук).
fn pad_silence(t0: Instant, sent: u64, out: &mut Vec<i16>) {
    let expected = (t0.elapsed().as_secs_f64() * OUT_RATE) as u64;
    let have = sent + out.len() as u64 / 2;
    if have + 2400 < expected {
        let n = (expected - have - 1200) as usize;
        out.extend(std::iter::repeat_n(0i16, n * 2));
    }
}

fn audio_loop(sh: &Shared) {
    // звук начинаем вместе с первым кадром видео — иначе он обгонит картинку
    while sh.frames.load(Relaxed) == 0 && !sh.stop_audio.load(Relaxed) {
        std::thread::sleep(Duration::from_millis(5));
    }
    let t0 = Instant::now();
    let mut sent = 0u64;
    let mut out: Vec<i16> = Vec::with_capacity(48_000);
    let r = unsafe { loopback(sh, t0, &mut sent, &mut out) };
    if r.is_err() {
        // звук не взяли — пишем тишину, чтобы видео не встало
        while !sh.stop_audio.load(Relaxed) {
            std::thread::sleep(Duration::from_millis(20));
            pad_silence(t0, sent, &mut out);
            send_audio(sh, &mut out, &mut sent);
        }
    }
}

unsafe fn loopback(sh: &Shared, t0: Instant, sent: &mut u64, out: &mut Vec<i16>) -> windows::core::Result<()> {
    use windows::Win32::Media::Audio::{
        eConsole, eRender, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator,
        AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK,
    };
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED};

    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
    let dev = en.GetDefaultAudioEndpoint(eRender, eConsole)?;
    let client: IAudioClient = dev.Activate(CLSCTX_ALL, None)?;
    let pwfx = client.GetMixFormat()?;
    let wf = *pwfx;
    let ch = { wf.nChannels } as usize;
    let rate = { wf.nSamplesPerSec } as f64;
    let bits = { wf.wBitsPerSample };
    let tag = { wf.wFormatTag };
    let sub = if tag == 0xFFFE { std::ptr::read_unaligned((pwfx as *const u8).add(24) as *const u32) } else { 0 };
    let is_float = tag == 3 || (tag == 0xFFFE && sub == 3);
    let init = client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, 2_000_000, 0, pwfx, None);
    CoTaskMemFree(Some(pwfx as *const c_void));
    init?;
    if ch == 0 || rate < 8000.0 || !(is_float && bits == 32 || !is_float && (bits == 16 || bits == 32 || bits == 24)) {
        return Err(windows::core::Error::from(windows::Win32::Foundation::E_FAIL));
    }
    let cap: IAudioCaptureClient = client.GetService()?;
    client.Start()?;

    let step = rate / OUT_RATE;
    let mut pos = 0.0f64;
    let mut last = [0.0f32; 2];
    let bpf = ch * (bits as usize / 8);
    let read = |data: *const u8, i: usize, c: usize| -> f32 {
        let p = data.add(i * bpf + c * (bits as usize / 8));
        if is_float {
            std::ptr::read_unaligned(p as *const f32)
        } else if bits == 16 {
            std::ptr::read_unaligned(p as *const i16) as f32 / 32768.0
        } else if bits == 24 {
            let v = (*p as i32) | ((*p.add(1) as i32) << 8) | ((*p.add(2) as i8 as i32) << 16);
            v as f32 / 8_388_608.0
        } else {
            std::ptr::read_unaligned(p as *const i32) as f32 / 2_147_483_648.0
        }
    };
    let to16 = |v: f32| (v.clamp(-1.0, 1.0) * 32767.0) as i16;
    while !sh.stop_audio.load(Relaxed) {
        std::thread::sleep(Duration::from_millis(10));
        loop {
            let n = cap.GetNextPacketSize()?;
            if n == 0 {
                break;
            }
            let mut data: *mut u8 = std::ptr::null_mut();
            let mut frames = 0u32;
            let mut flags = 0u32;
            cap.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
            let silent = flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32) != 0 || data.is_null();
            for i in 0..frames as usize {
                let cur = if silent {
                    [0.0, 0.0]
                } else if ch == 1 {
                    let v = read(data, i, 0);
                    [v, v]
                } else {
                    [read(data, i, 0), read(data, i, 1)]
                };
                // простая линейная передискретизация в 48 кГц
                while pos < 1.0 {
                    let t = pos as f32;
                    out.push(to16(last[0] + (cur[0] - last[0]) * t));
                    out.push(to16(last[1] + (cur[1] - last[1]) * t));
                    pos += step;
                }
                pos -= 1.0;
                last = cur;
            }
            cap.ReleaseBuffer(frames)?;
        }
        pad_silence(t0, *sent, out);
        send_audio(sh, out, sent);
    }
    let _ = client.Stop();
    Ok(())
}

/// Список записей и скриншотов в папке (новые сверху).
pub fn recent(limit: usize) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(out_dir()) else { return Vec::new() };
    let mut v: Vec<(std::time::SystemTime, PathBuf)> = rd
        .flatten()
        .filter(|e| {
            let p = e.path();
            matches!(p.extension().and_then(|x| x.to_str()).map(|x| x.to_ascii_lowercase()).as_deref(), Some("mp4"))
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    v.sort_by(|a, b| b.0.cmp(&a.0));
    v.into_iter().take(limit).map(|(_, p)| p).collect()
}

pub fn file_label(p: &Path) -> String {
    let name = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let mb = std::fs::metadata(p).map(|m| m.len() as f64 / 1_048_576.0).unwrap_or(0.0);
    format!("{name} · {mb:.1} МБ")
}
