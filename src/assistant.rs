//! Живой помощник в углу экрана игры: прозрачный клик-сквозь оверлей (как свой прицел и Crosshair X) —
//! в игру ничего не внедряется, бана нет. Окно и рендер живут в ОТДЕЛЬНОМ потоке (~60 FPS, timeBeginPeriod),
//! основное окно лишь пишет снимок «что показать» — анимация не зависит от очереди сообщений главного окна.
//! Если известен полный скин Roblox игрока — показывается ТОЛЬКО ОН (один в один, целиком, с плавным бобо́м);
//! если скина нет — блочный персонаж с живым лицом (моргает, подмигивает, смотрит по сторонам).
//! Эмоции по ситуации: ИИ думает → пузырь «…»; просадка FPS → капля пота и подпись «FPS N»; запись/скриншот/
//! повтор сохранены → праздник (конфетти + звёзды); иногда просто танцует. Панель — вкладка «Помощник».

use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{HWND, POINT, RECT, SIZE};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::gfx;

#[link(name = "winmm")]
extern "system" {
    fn timeBeginPeriod(period: u32) -> u32;
    fn timeEndPeriod(period: u32) -> u32;
}

const W: i32 = 100;
const H: i32 = 134;

#[derive(Clone, Copy, PartialEq)]
enum Mood {
    Idle,
    Wave,
    Think,
    Worry,
    /// праздник: записали/сохранили/ИИ ответил — конфетти и звёзды
    Celeb,
    /// просто танцует (редкий выход из «просто живёт»)
    Dance,
}

/// Снимок «что показывать»: основное окно пишет его ~30 раз в секунду, поток помощника читает
/// и рисует на своей частоте — UI больше не мешает рендеру (из-за этого он и «дёргался»).
#[derive(Clone, Default)]
struct Shared {
    want: bool,
    fps: Option<u32>,
    fps_hot: bool,
    busy: bool,
    size: u8,
    corner: u8,
    scale: f32,
    alpha: u8,
    bubble: bool,
    fx: bool,
    skin: Option<Arc<gfx::Img>>,
    /// фразы, которые помощник должен произнести вслух (чат ИИ / детектор убийств)
    lines: Vec<String>,
    /// радуемся (конфетти) до этого момента
    happy_until: Option<Instant>,
}

/// Готовый скин после «плотной обрезки» и уменьшения с усреднением площади — собирается один раз, а не каждый кадр.
struct SkinCache {
    /// (ptr Arc<Img> скина, w, h, len px) — пересобираем при смене скина
    key: (usize, i32, i32, usize),
    img: gfx::Img,
}

impl SkinCache {
    /// Пересобрать, если скин сменился (или размер). `dw`,`dh` — размер на экране.
    fn get<'a>(cache: &'a mut Option<SkinCache>, skin: &gfx::Img, skin_key: (usize, i32, i32, usize), dw: i32, dh: i32, bbox: (i32, i32, i32, i32)) -> &'a SkinCache {
        let (bx, by, bw, bh) = bbox;
        let fresh = cache.as_ref().map(|c| c.key == skin_key && c.img.w == dw && c.img.h == dh).unwrap_or(false);
        if !fresh {
            // плотно обрезаем и уменьшаем с усреднением площади — края получаются ровные, без «лесенки»
            let mut crop = gfx::Img { w: bw, h: bh, px: Vec::with_capacity((bw * bh) as usize) };
            for y in 0..bh {
                let src_y = (by + y) as usize * skin.w as usize + bx as usize;
                crop.px.extend_from_slice(&skin.px[src_y..src_y + bw as usize]);
            }
            let disp = crop.fit(dw, dh);
            *cache = Some(SkinCache { key: skin_key, img: disp });
        }
        cache.as_ref().unwrap()
    }
}

/// Всё, что живёт в отдельном потоке помощника: окно, кадровый буфер, GDI-текст.
/// Основной поток с этим не делит ни ничего, кроме снимка `Shared` — поэтому игра
/// и тяжёлые таймеры основной очереди сообщений не «замораживают» анимацию.
struct Core {
    hwnd: HWND,
    shown: bool,
    t0: Instant,
    last: Instant,
    prev_mood: Option<Mood>,
    burst_at: Option<Instant>,
    /// DIB-секция пересоздаётся только при смене размера (раньше — каждый кадр, отсюда «мигание»)
    dib_dc: HDC,
    dib_bmp: HBITMAP,
    dib_old: HGDIOBJ,
    dib_bits: *mut core::ffi::c_void,
    dib_w: i32,
    dib_h: i32,
    /// раз в 2 с напоминаем Windows, что мы — поверх всех
    top_at: Instant,
    cache: Option<SkinCache>,
    /// облачко с текстом: что показать и до какого момента
    line: Option<(String, Instant)>,
    /// когда ИИ начал думать (для «Думаю… Ns»)
    think_since: Option<Instant>,
    prev_busy: bool,
    /// непрозрачность окна 40..=255 (настройка «Прозрачность»)
    alpha8: u8,
    /// облачко с мыслями
    bubble_on: bool,
    /// искры, ноты, конфетти (если выключить — меньше движения)
    fx_on: bool,
    /// переиспользуемый буфер кадра (не выделяем мегабайты каждый кадр)
    frame: Vec<u32>,
    /// premultiplied-копия для UpdateLayeredWindow (тоже переиспользуется)
    pm: Vec<u32>,
    /// текст поверх кадра — рисуем настоящим шрифтом через GDI после блита (чётко, в отличие от 3×5)
    text_cmds: Vec<TextCmd>,
    /// кэш HFONT по (высота, жирность) — не создаём шрифт каждый кадр
    fonts: Vec<(i32, i32, HFONT)>,
    /// размер текущего кадра в пикселях
    frame_w: i32,
    frame_h: i32,
    /// технический холст, куда GDI рисует текст белым — потом смешиваем по покрытию (чёткий текст по-русски)
    text_dc: HDC,
    text_bmp: HBITMAP,
    text_old: HGDIOBJ,
    text_bits: *mut core::ffi::c_void,
    text_dim: (i32, i32),
}

/// Ручка помощника для основного окна: мгновенная запись «что показать», никакого рендера на UI-потоке.
/// Рендер и само окно — в отдельном потоке (см. thread_entry).
pub struct Assistant {
    shared: Arc<Mutex<Shared>>,
    hwnd: Arc<AtomicIsize>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    /// идентичность текущего скина — чтобы не класть новый Arc при каждом вызове
    skin_key: Option<(usize, i32, i32, usize)>,
}

/// Одна надпись поверх кадра. x/y/w/h в логических пикселях кадра, цвет — COLORREF (BGR).
struct TextCmd {
    s: String,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    size: i32,
    weight: i32,
    color: u32,
    align: u32, // DT_LEFT / DT_CENTER
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: usize, l: isize) -> isize {
    if m == WM_NCHITTEST {
        return HTTRANSPARENT as isize;
    }
    DefWindowProcW(h, m, w, l)
}

fn monitor_rect() -> RECT {
    unsafe {
        let fg = GetForegroundWindow();
        let mon = MonitorFromWindow(fg, MONITOR_DEFAULTTOPRIMARY);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(mon, &mut mi);
        mi.rcMonitor
    }
}

// ---------- пиксельные помощники ----------

#[inline]
fn put(px: &mut [u32], w: i32, x: i32, y: i32, la: f32, r: f32, g: f32, b: f32) {
    if x < 0 || y < 0 {
        return;
    }
    let i = (y as usize) * (w as usize) + x as usize;
    if i >= px.len() || la <= 0.0 {
        return;
    }
    let s = px[i];
    let a = (s >> 24) as f32 / 255.0;
    let sr = (s & 0xFF) as f32;
    let sg = ((s >> 8) & 0xFF) as f32;
    let sb = ((s >> 16) & 0xFF) as f32;
    let na = la + a * (1.0 - la);
    if na <= 0.0 {
        return;
    }
    let nr = (r * la + sr * a * (1.0 - la)) / na;
    let ng = (g * la + sg * a * (1.0 - la)) / na;
    let nb = (b * la + sb * a * (1.0 - la)) / na;
    px[i] = ((na * 255.0).round().clamp(0.0, 255.0) as u32) << 24
        | (nb.round().clamp(0.0, 255.0) as u32) << 16
        | (ng.round().clamp(0.0, 255.0) as u32) << 8
        | nr.round().clamp(0.0, 255.0) as u32;
}

#[inline]
fn sd_roundrect(px: f32, py: f32, cx: f32, cy: f32, hx: f32, hy: f32, rad: f32) -> f32 {
    let qx = (px - cx).abs() - (hx - rad);
    let qy = (py - cy).abs() - (hy - rad);
    let ax = qx.max(0.0);
    let ay = qy.max(0.0);
    (ax * ax + ay * ay).sqrt() + qx.max(qy).min(0.0) - rad
}

#[inline]
fn sd_circle(px: f32, py: f32, cx: f32, cy: f32, r: f32) -> f32 {
    ((px - cx).powi(2) + (py - cy).powi(2)).sqrt() - r
}

#[inline]
fn sd_capsule(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32, r: f32) -> f32 {
    let pax = px - ax;
    let pay = py - ay;
    let bax = bx - ax;
    let bay = by - ay;
    let h = ((pax * bax + pay * bay) / (bax * bax + bay * bay).max(1e-6)).clamp(0.0, 1.0);
    ((pax - bax * h).powi(2) + (pay - bay * h).powi(2)).sqrt() - r
}

#[inline]
fn aa(d: f32) -> f32 {
    (0.5 - d).clamp(0.0, 1.0)
}

fn fill_shape(
    px: &mut [u32],
    w: i32,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    sd: impl Fn(f32, f32) -> f32,
    col: (f32, f32, f32),
    alpha: f32,
) {
    let (r, g, b) = col;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let d = sd(x as f32 + 0.5, y as f32 + 0.5);
            if d < 1.0 {
                put(px, w, x, y, aa(d) * alpha, r, g, b);
            }
        }
    }
}

fn stroke_shape(
    px: &mut [u32],
    w: i32,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    sd: impl Fn(f32, f32) -> f32,
    col: (f32, f32, f32),
    width: f32,
    alpha: f32,
) {
    let (r, g, b) = col;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let d = sd(x as f32 + 0.5, y as f32 + 0.5).abs() - width * 0.5;
            if d < 1.0 {
                put(px, w, x, y, aa(d) * alpha, r, g, b);
            }
        }
    }
}

/// Четырехлучевая «звёздочка»: ядро + скрещённые лучи. Силуэт используем для искр и награды.
fn star_shape(px: f32, py: f32, cx: f32, cy: f32, r: f32) -> f32 {
    let diag = sd_capsule(px, py, cx - r, cy - r, cx + r, cy + r, r * 0.24)
        .min(sd_capsule(px, py, cx - r, cy + r, cx + r, cy - r, r * 0.24));
    let cross = sd_capsule(px, py, cx, cy - r * 1.5, cx, cy + r * 1.5, r * 0.28)
        .min(sd_capsule(px, py, cx - r * 1.5, cy, cx + r * 1.5, cy, r * 0.28));
    sd_circle(px, py, cx, cy, r * 0.46).min(diag).min(cross)
}

/// Мягкий блик: закрашенный кружок низкой альфы (для свечения под искрой).
fn glow_circle(px: &mut [u32], w: i32, h: i32, cx: f32, cy: f32, r: f32, col: (f32, f32, f32), alpha: f32) {
    let r_i = (r + 1.0).ceil() as i32;
    let x0 = (cx as i32 - r_i).max(0);
    let y0 = (cy as i32 - r_i).max(0);
    let x1 = (cx as i32 + r_i).min(w - 1);
    let y1 = (cy as i32 + r_i).min(h - 1);
    for y in y0..=y1 {
        for x in x0..=x1 {
            let d = (((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt()) / r;
            if d <= 1.0 {
                put(px, w, x, y, (1.0 - d) * alpha * 0.5, col.0, col.1, col.2);
            }
        }
    }
}

// ---------- персонаж ----------

const SKIN: (f32, f32, f32) = (240.0, 200.0, 170.0);
const SKIN_D: (f32, f32, f32) = (190.0, 146.0, 118.0);
const HOOD: (f32, f32, f32) = (74.0, 122.0, 229.0);
const HOOD_D: (f32, f32, f32) = (45.0, 84.0, 175.0);
const PANTS: (f32, f32, f32) = (30.0, 34.0, 48.0);
const SHOE: (f32, f32, f32) = (232.0, 236.0, 244.0);
const BUBBLE: (f32, f32, f32) = (248.0, 250.0, 255.0);
const BUBBLE_D: (f32, f32, f32) = (40.0, 46.0, 60.0);
const AMBER: (f32, f32, f32) = (206.0, 146.0, 64.0);
const GREEN: (f32, f32, f32) = (66.0, 153.0, 99.0);
const FACE: (f32, f32, f32) = (40.0, 34.0, 30.0);
const CONFETTI: [(f32, f32, f32); 4] = [(110.0, 156.0, 246.0), (248.0, 250.0, 255.0), (66.0, 153.0, 99.0), (246.0, 214.0, 130.0)];

struct Pose {
    bob: f32,
    l_elbow: (f32, f32),
    l_hand: (f32, f32),
    r_elbow: (f32, f32),
    r_hand: (f32, f32),
}

fn pose(mood: Mood, t: f32) -> Pose {
    match mood {
        Mood::Idle => Pose {
            bob: (t * 1.7).sin() * 3.6 + (t * 0.6 + 1.3).sin() * 1.2,
            l_elbow: (22.0 + (t * 0.9).sin() * 0.9, 68.0),
            l_hand: (19.0 + (t * 0.9 + 1.1).sin() * 1.6, 84.0),
            r_elbow: (66.0 + (t * 0.9 + 2.6).sin() * 0.9, 68.0),
            r_hand: (69.0 + (t * 0.9 + 3.7).sin() * 1.6, 84.0),
        },
        Mood::Wave => {
            let w = (t * 5.0).sin() * 10.0;
            Pose {
                bob: (t * 1.7).sin() * 1.8,
                l_elbow: (22.0, 68.0),
                l_hand: (19.0, 84.0),
                r_elbow: (74.0, 50.0),
                r_hand: (73.0 + w * 0.35, 27.0 + w.abs() * 0.18),
            }
        }
        Mood::Think => Pose {
            bob: (t * 1.3).sin() * 1.4,
            l_elbow: (22.0, 68.0),
            l_hand: (19.0, 84.0),
            r_elbow: (76.0, 70.0),
            r_hand: (56.0, 47.0),
        },
        Mood::Worry => Pose {
            bob: (t * 5.5).sin() * 0.8,
            l_elbow: (21.0, 67.0),
            l_hand: (24.0, 82.0),
            r_elbow: (67.0, 67.0),
            r_hand: (64.0, 82.0),
        },
        Mood::Celeb => {
            let b = (t * 4.6).sin().abs() * 6.0;
            let swing = (t * 4.6).sin() * 7.0;
            Pose {
                bob: -b,
                l_elbow: (18.0 + swing * 0.3, 45.0),
                l_hand: (24.0 + swing, 28.0),
                r_elbow: (70.0 - swing * 0.3, 45.0),
                r_hand: (64.0 - swing, 28.0),
            }
        }
        Mood::Dance => {
            let w2 = (t * 4.2).sin();
            Pose {
                bob: -((t * 8.4).sin().abs()) * 3.2,
                l_elbow: (21.0 - w2 * 4.0, 52.0 + w2 * 6.0),
                l_hand: (25.0 - w2 * 6.0, 34.0 + w2 * 8.0),
                r_elbow: (67.0 + w2 * 4.0, 52.0 - w2 * 6.0),
                r_hand: (63.0 + w2 * 6.0, 34.0 - w2 * 8.0),
            }
        }
    }
}

fn blink_factor(t: f32) -> f32 {
    let dt = t % 4.3;
    if dt < 0.13 {
        let u = (dt - 0.065) / 0.065;
        1.0 - 0.85 * (1.0 - u.abs()).max(0.0)
    } else {
        1.0
    }
}

/// Подмигнуть (один глаз) — раз в ~13 с. Возвращает (левый, правый) множитель открытости глаза.
fn wink(t: f32) -> (f32, f32) {
    let dt = t % 13.0;
    if dt < 0.42 {
        (0.12, 1.0)
    } else {
        (1.0, 1.0)
    }
}

impl Drop for Core {
    fn drop(&mut self) {
        unsafe {
            for (_, _, f) in std::mem::take(&mut self.fonts) {
                DeleteObject(f);
            }
            if !self.text_bmp.is_null() {
                SelectObject(self.text_dc, self.text_old);
                DeleteObject(self.text_bmp);
            }
            if !self.text_dc.is_null() {
                DeleteDC(self.text_dc);
            }
            if !self.dib_bmp.is_null() {
                SelectObject(self.dib_dc, self.dib_old);
                DeleteObject(self.dib_bmp);
                self.dib_bmp = null_mut();
            }
            if !self.dib_dc.is_null() {
                DeleteDC(self.dib_dc);
                self.dib_dc = null_mut();
            }
        }
    }
}

impl Assistant {
    /// Создать поток помощника и дождаться создания окна (но не дольше ~1.5 с — и так справится).
    pub unsafe fn new(hinst: windows_sys::Win32::Foundation::HINSTANCE) -> Assistant {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let hwnd = Arc::new(AtomicIsize::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let shared2 = shared.clone();
        let hwnd2 = hwnd.clone();
        let stop2 = stop.clone();
        let hinst_i = hinst as isize;
        let thread = std::thread::Builder::new()
            .name("assistant".into())
            .spawn(move || unsafe { thread_entry(hinst_i, shared2, hwnd2, stop2) })
            .ok();
        for _ in 0..150 {
            if hwnd.load(Relaxed) != 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        Assistant { shared, hwnd, stop, thread, skin_key: None }
    }

    /// Записать снимок «что показывать». Рендером и окном занимается отдельный поток —
    /// основное окно больше никогда не ждёт покадровую работу помощника.
    pub fn set_state(&mut self, want: bool, fps: Option<u32>, fps_hot: bool, busy: bool, size: u8, corner: u8, scale: f32, skin: Option<&gfx::Img>, alpha: u8, bubble: bool, fx: bool) {
        let key = skin.map(|i| (i.px.as_ptr() as usize, i.w, i.h, i.px.len()));
        if let Ok(mut g) = self.shared.lock() {
            g.want = want;
            g.fps = fps;
            g.fps_hot = fps_hot;
            g.busy = busy;
            g.size = size;
            g.corner = corner;
            g.scale = scale;
            g.alpha = alpha;
            g.bubble = bubble;
            g.fx = fx;
            if key != self.skin_key {
                g.skin = skin.map(|i| Arc::new(i.clone()));
                self.skin_key = key;
            }
        }
    }

    /// Порадоваться (конфетти) 4.5 с.
    pub fn poke_happy(&self) {
        if let Ok(mut g) = self.shared.lock() {
            g.happy_until = Some(Instant::now() + Duration::from_secs_f32(4.5));
        }
    }

    /// Показать облачко с репликой на ~6 секунд (событие / ответ ИИ / убийство в ленте).
    pub fn set_line(&self, s: &str) {
        // одна строка: переносы схлопываем, иначе DT_SINGLELINE обрежет странно
        let s: Vec<&str> = s.split_whitespace().collect();
        let s = s.join(" ");
        if s.is_empty() {
            return;
        }
        let cut = s.chars().take(46).collect::<String>();
        let cut = if s.chars().count() > 46 { format!("{cut}…") } else { cut };
        if let Ok(mut g) = self.shared.lock() {
            if g.lines.len() >= 4 {
                g.lines.remove(0);
            }
            g.lines.push(cut);
        }
    }

    pub fn keep_on_top(&self) {
        let h = self.hwnd.load(Relaxed);
        if h != 0 {
            unsafe {
                SetWindowPos(h as HWND, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
    }
}

impl Core {
    fn new(t0: Instant, hwnd: HWND) -> Core {
        Core {
            hwnd,
            shown: false,
            t0,
            last: t0,
            prev_mood: None,
            burst_at: None,
            dib_dc: null_mut(),
            dib_bmp: null_mut(),
            dib_old: null_mut(),
            dib_bits: null_mut(),
            dib_w: 0,
            dib_h: 0,
            top_at: t0,
            cache: None,
            line: None,
            think_since: None,
            prev_busy: false,
            alpha8: 255,
            bubble_on: true,
            fx_on: true,
            frame: Vec::new(),
            pm: Vec::new(),
            text_cmds: Vec::new(),
            fonts: Vec::new(),
            frame_w: 0,
            frame_h: 0,
            text_dc: null_mut(),
            text_bmp: null_mut(),
            text_old: null_mut(),
            text_bits: null_mut(),
            text_dim: (0, 0),
        }
    }

    /// Один тик анимации: читает свежий снимок и перерисовывается при смене состояния/времени (~60 FPS).
    /// Вызывается только из потока помощника.
    fn render_tick(&mut self, s: Shared) {
        if self.hwnd.is_null() {
            return;
        }
        if !s.want {
            if self.shown {
                unsafe {
                    ShowWindow(self.hwnd, SW_HIDE);
                }
                self.shown = false;
            }
            return;
        }
        let now = Instant::now();
        if now.duration_since(self.last).as_millis() < 14 {
            return; // ~60 кадров в секунду: плавно, и на игру почти не грузит
        }
        self.last = now;
        self.alpha8 = s.alpha.clamp(40, 255);
        self.bubble_on = s.bubble;
        self.fx_on = s.fx;
        // ИИ начал думать — запоминаем момент, чтобы показать «Думаю… Ns»
        if s.busy {
            if !self.prev_busy {
                self.think_since = Some(now);
            }
        } else {
            self.think_since = None;
        }
        self.prev_busy = s.busy;
        // строчка в облачке, если она уже протухла — чистим
        if self.line.as_ref().is_some_and(|(_, until)| now >= *until) {
            self.line = None;
        }
        // фразы из очереди — показываем последнюю (событие/ответ ИИ/убийство)
        for phrase in s.lines {
            self.line = Some((phrase, now + Duration::from_secs(6)));
        }
        let t = now.duration_since(self.t0).as_secs_f32();
        let mood = if s.happy_until.is_some_and(|u| now < u) {
            Mood::Celeb
        } else if s.busy {
            Mood::Think
        } else if s.fps_hot {
            Mood::Worry
        } else {
            let cyc = t % 47.0;
            if cyc > 40.5 && cyc < 44.0 {
                Mood::Dance
            } else if cyc > 30.0 && cyc < 33.5 {
                Mood::Wave
            } else {
                Mood::Idle
            }
        };
        if self.prev_mood != Some(mood) {
            self.prev_mood = Some(mood);
            self.burst_at = Some(now);
        }
        let burst = self.burst_at.map(|b| (now - b).as_secs_f32()).filter(|&s| s < 1.15);
        let k_mul = [1.15f32, 1.6, 2.15][s.size.min(2) as usize];
        let (w, h) = self.render(t, mood, s.fps, k_mul, burst, s.skin.as_deref(), now);
        let mr = monitor_rect();
        let m = (14.0 * s.scale).round() as i32;
        let (x, y) = match s.corner.min(3) {
            0 => (mr.right - w - m, mr.top + m),
            1 => (mr.left + m, mr.top + m),
            2 => (mr.right - w - m, mr.bottom - h - m),
            _ => (mr.left + m, mr.bottom - h - m),
        };
        self.push(x, y, w, h);
        if !self.shown {
            unsafe {
                ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
            self.shown = true;
        }
    }

    fn push(&mut self, x: i32, y: i32, w: i32, h: i32) {
        self.composite_text();
        // premultiplied BGRA для UpdateLayeredWindow — буфер переиспользуем между кадрами (без аллокаций)
        self.pm.clear();
        if self.pm.capacity() < self.frame.len() {
            self.pm.reserve(self.frame.len());
        }
        for &s in &self.frame {
            let a = s >> 24;
            let r = (s & 0xFF) * a / 255;
            let g = ((s >> 8) & 0xFF) * a / 255;
            let b = ((s >> 16) & 0xFF) * a / 255;
            self.pm.push(a << 24 | r << 16 | g << 8 | b);
        }
        unsafe {
            let screen = GetDC(null_mut());
            // DIB-секцию держим между кадрами: пересоздаём только при смене размера
            if self.dib_bmp.is_null() || self.dib_w != w || self.dib_h != h {
                if !self.dib_bmp.is_null() {
                    SelectObject(self.dib_dc, self.dib_old);
                    DeleteObject(self.dib_bmp);
                    self.dib_bmp = null_mut();
                    self.dib_bits = null_mut();
                }
                if self.dib_dc.is_null() {
                    self.dib_dc = CreateCompatibleDC(screen);
                }
                let mut bi: BITMAPINFO = std::mem::zeroed();
                bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
                bi.bmiHeader.biWidth = w;
                bi.bmiHeader.biHeight = -h;
                bi.bmiHeader.biPlanes = 1;
                bi.bmiHeader.biBitCount = 32;
                bi.bmiHeader.biCompression = BI_RGB;
                let mut bits: *mut core::ffi::c_void = null_mut();
                let bmp = CreateDIBSection(self.dib_dc, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
                if !bmp.is_null() && !bits.is_null() {
                    self.dib_old = SelectObject(self.dib_dc, bmp);
                    self.dib_bmp = bmp;
                    self.dib_bits = bits;
                    self.dib_w = w;
                    self.dib_h = h;
                }
            }
            if !self.dib_bmp.is_null() && !self.dib_bits.is_null() {
                std::ptr::copy_nonoverlapping(self.pm.as_ptr(), self.dib_bits as *mut u32, self.pm.len());
                let dst = POINT { x, y };
                let sz = SIZE { cx: w, cy: h };
                let src = POINT { x: 0, y: 0 };
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: self.alpha8,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                // pptDst сам двигает окно — отдельный SetWindowPos не нужен
                UpdateLayeredWindow(self.hwnd, screen, &dst, &sz, self.dib_dc, &src, 0, &blend, ULW_ALPHA);
                // раз в 2 с напоминаем, что мы — поверх всех (дешевле, чем каждый кадр)
                if self.top_at.elapsed() >= std::time::Duration::from_secs(2) {
                    self.top_at = Instant::now();
                    SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                }
            }
            ReleaseDC(null_mut(), screen);
        }
    }

    /// Текст — настоящим шрифтом: GDI рисует белым на техническом холсте, мы переносим по покрытию в кадр
    /// (так ClearType/субпиксельные края превращаются в обычную альфу, а не портят канал смешивания).
    fn ensure_text_scratch(&mut self, w: i32, h: i32) {
        if self.text_dim == (w, h) && !self.text_bmp.is_null() {
            return;
        }
        unsafe {
            if !self.text_bmp.is_null() {
                SelectObject(self.text_dc, self.text_old);
                DeleteObject(self.text_bmp);
                self.text_bmp = null_mut();
                self.text_bits = null_mut();
            }
            if self.text_dc.is_null() {
                let screen = GetDC(null_mut());
                self.text_dc = CreateCompatibleDC(screen);
                ReleaseDC(null_mut(), screen);
            }
            if self.text_dc.is_null() {
                return;
            }
            let mut bi: BITMAPINFO = std::mem::zeroed();
            bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = w;
            bi.bmiHeader.biHeight = -h;
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            bi.bmiHeader.biCompression = BI_RGB;
            let mut bits: *mut core::ffi::c_void = null_mut();
            let bmp = CreateDIBSection(self.text_dc, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if !bmp.is_null() && !bits.is_null() {
                self.text_old = SelectObject(self.text_dc, bmp);
                self.text_bmp = bmp;
                self.text_bits = bits;
                self.text_dim = (w, h);
            }
        }
    }

    /// Вписать надписи в готовый кадр (до premultiplied-блита), затем список команд очищается.
    fn composite_text(&mut self) {
        if self.text_cmds.is_empty() {
            return;
        }
        let (w, h) = (self.frame_w.max(1), self.frame_h.max(1));
        self.ensure_text_scratch(w, h);
        if self.text_bits.is_null() {
            self.text_cmds.clear();
            return;
        }
        let cmds = std::mem::take(&mut self.text_cmds);
        for c in cmds {
            unsafe {
                let len = (w * h) as usize * 4;
                std::ptr::write_bytes(self.text_bits as *mut u8, 0, len);
                let idx = self.fonts.iter().position(|(s, wt, _)| *s == c.size && *wt == c.weight);
                let font = match idx {
                    Some(i) => self.fonts[i].2,
                    None => {
                        let fnt = gfx::font(c.size, c.weight, false, "Segoe UI");
                        self.fonts.push((c.size, c.weight, fnt));
                        fnt
                    }
                };
                let of = SelectObject(self.text_dc, font);
                SetBkMode(self.text_dc, TRANSPARENT as i32);
                SetTextColor(self.text_dc, 0x00FFFFFF);
                let mut rc: RECT = gfx::rect(c.x, c.y, c.x + c.w, c.y + c.h);
                let wide: Vec<u16> = c.s.encode_utf16().collect();
                DrawTextW(self.text_dc, wide.as_ptr(), wide.len() as i32, &mut rc, DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | c.align);
                SelectObject(self.text_dc, of);
                // покрытие = яркость нарисованного белым (каналы = доли покрытия при чёрном фоне)
                let scratch = std::slice::from_raw_parts(self.text_bits as *const u32, (w * h) as usize);
                let (tr, tg, tb) = ((c.color & 0xFF) as f32, ((c.color >> 8) & 0xFF) as f32, ((c.color >> 16) & 0xFF) as f32);
                for i in 0..scratch.len() {
                    let s = scratch[i];
                    let cov = ((s & 0xFF).max((s >> 8) & 0xFF).max((s >> 16) & 0xFF)) as f32 / 255.0;
                    if cov <= 0.02 {
                        continue;
                    }
                    let mut dst = self.frame[i];
                    let a = (dst >> 24) as f32 / 255.0;
                    let dr = (dst & 0xFF) as f32;
                    let dg = ((dst >> 8) & 0xFF) as f32;
                    let db = ((dst >> 16) & 0xFF) as f32;
                    let na = cov + a * (1.0 - cov);
                    if na <= 0.0 {
                        continue;
                    }
                    let nr = (tr * cov + dr * a * (1.0 - cov)) / na;
                    let ng = (tg * cov + dg * a * (1.0 - cov)) / na;
                    let nb = (tb * cov + db * a * (1.0 - cov)) / na;
                    dst = ((na * 255.0) as u32) << 24 | ((nb as u32) << 16) | ((ng as u32) << 8) | (nr as u32);
                    self.frame[i] = dst;
                }
            }
        }
    }

    fn render(&mut self, t: f32, mood: Mood, fps: Option<u32>, k_mul: f32, burst: Option<f32>, skin: Option<&gfx::Img>, now: Instant) -> (i32, i32) {
        let k = k_mul;
        let w = (W as f32 * k) as i32;
        let h = (H as f32 * k) as i32;
        self.frame.clear();
        self.frame.resize((w * h) as usize, 0);
        self.frame_w = w;
        self.frame_h = h;
        let mut px = &mut self.frame;
        self.text_cmds.clear();
        let p = pose(mood, t);
        // никакого округления до целых пикселей: субпиксельный боб + AA — движение непрерывное, а не «в 2 FPS»
        let bob = p.bob * k / 1.6;
        // центр головы для эффектов (звёзды, искры): у скина — выше, у блочного — по hy
        let mut fx_cx = 44.0 * k;
        let mut fx_cy = 46.0 * k + bob;
        let mut orbit_rx = 26.5 * k;
        let mut orbit_ry = 22.5 * k;
        // тень под ногами
        fill_shape(
            &mut px, w,
            (14.0 * k) as i32, (112.0 * k) as i32, (74.0 * k) as i32, (124.0 * k) as i32,
            |x, y| (x - 44.0 * k).powi(2) / (26.0 * k).powi(2) + (y - 118.0 * k).powi(2) / (4.5 * k).powi(2) - 1.0,
            (0.0, 0.0, 0.0),
            0.32,
        );
        // конфетти в празднике — падает сверху, покачиваясь
        if self.fx_on && mood == Mood::Celeb {
            for i in 0..20u32 {
                let seed = i.wrapping_mul(2654435761) >> 8;
                let base_x = 8.0 + (seed % 84) as f32;
                let fall = (t * 0.9 + (seed % 97) as f32 / 41.0) % 2.4;
                let sway = (t * 2.2 + i as f32 * 1.7).sin() * 4.0;
                let cy = fall * 46.0;
                let alpha = (2.2 - fall).clamp(0.0, 1.0) * (fall / 0.25).clamp(0.0, 1.0);
                if alpha <= 0.02 {
                    continue;
                }
                let col = CONFETTI[(seed % 4) as usize];
                fill_shape(
                    &mut px, w,
                    ((base_x + sway - 1.6) * k) as i32, (cy * k) as i32, ((base_x + sway + 1.6) * k) as i32, ((cy + 2.6) * k) as i32,
                    |x, y| {
                        sd_roundrect(
                            x, y,
                            (base_x + sway) * k, (cy + 1.3) * k,
                            1.6 * k, 1.3 * k,
                            0.5 * k,
                        )
                    },
                    col,
                    alpha * 0.95,
                );
            }
        }
        if let Some(skin_img) = skin {
            // ---------- свой скин из Roblox: один в один ----------
            let (bx, by, bw, bh) = tight_bbox(skin_img);
            let avail_w = w as f32 - 6.0 * k;
            let avail_h = 110.0 * k;
            let sc = (avail_w / bw as f32).min(avail_h / bh as f32);
            let dw = ((bw as f32 * sc).round() as i32).max(1);
            let dh = ((bh as f32 * sc).round() as i32).max(1);
            // уменьшаем один раз (с усреднением площади) и запоминаем — не каждый кадр заново
            let key = (skin_img.px.as_ptr() as usize, skin_img.w, skin_img.h, skin_img.px.len());
            let cache = SkinCache::get(&mut self.cache, skin_img, key, dw, dh, (bx, by, bw, bh));
            let dw = cache.img.w;
            let dh = cache.img.h;
            let flip = (mood == Mood::Dance || mood == Mood::Wave) && (t * 1.9).sin() < 0.0;
            // живое покачивание: танец — широкое, спокойное состояние — мягкий дрейф по горизонтали
            let sway = if mood == Mood::Dance { (t * 4.2).sin() * 5.5 * k } else { (t * 0.55).sin() * 2.3 * k };
            let hop = if mood == Mood::Celeb { (t * 6.1).sin().abs() * -4.5 * k } else { 0.0 };
            // субпиксельные координаты: плавное непрерывное движение без «ступенек»
            let dx_f = (w - dw) as f32 / 2.0 + sway;
            let dy_f = 3.0 * k + bob + hop;
            let ddx = dx_f.round() as i32;
            let ddy = dy_f.round() as i32;
            // золотое сияние за спиной в празднике
            if mood == Mood::Celeb && self.fx_on {
                glow_circle(&mut px, w, h, w as f32 / 2.0 + sway, dy_f + dh as f32 * 0.45, 34.0 * k, (255.0, 214.0, 130.0), 0.5);
            }
            // субпиксели по обеим осям: билинейка по кэшу — края едут мягко, без «ступенек» даже при медленном бобе
            let sfx = dx_f - ddx as f32;
            let sfy = dy_f - ddy as f32;
            let wx = sfx.clamp(0.0, 1.0);
            let wy = sfy.clamp(0.0, 1.0);
            for y in 0..dh {
                let row = (y * dw) as usize;
                let row_next = if y + 1 < dh { row + dw as usize } else { row };
                let dst_y = y + ddy;
                for x in 0..dw {
                    let mut lx = x;
                    if flip {
                        lx = dw - 1 - x;
                    }
                    let src = cache.img.px[row + lx as usize];
                    let nx = (lx as i32 + if flip { -1 } else { 1 }).clamp(0, dw - 1) as usize;
                    let s00 = src;
                    let s01 = cache.img.px[row + nx];
                    let s10 = cache.img.px[row_next + lx as usize];
                    let s11 = cache.img.px[row_next + nx];
                    let (w00, w01, w10, w11) = ((1.0 - wx) * (1.0 - wy), wx * (1.0 - wy), (1.0 - wx) * wy, wx * wy);
                    // альфа-взвешенное усреднение четырёх соседей — прозрачное не «темнеет» и не «троит»
                    let mut acc_r = 0.0f32;
                    let mut acc_g = 0.0f32;
                    let mut acc_b = 0.0f32;
                    let mut acc_a = 0.0f32;
                    for (s, wt) in [(s00, w00), (s01, w01), (s10, w10), (s11, w11)] {
                        if wt <= 0.001 {
                            continue;
                        }
                        let a = (s >> 24) as f32 / 255.0 * wt;
                        acc_r += (s & 0xFF) as f32 * a;
                        acc_g += ((s >> 8) & 0xFF) as f32 * a;
                        acc_b += ((s >> 16) & 0xFF) as f32 * a;
                        acc_a += a;
                    }
                    if acc_a <= 0.02 {
                        continue;
                    }
                    put(&mut px, w, x + ddx, dst_y, acc_a.min(1.0), acc_r / acc_a.max(1e-6), acc_g / acc_a.max(1e-6), acc_b / acc_a.max(1e-6));
                }
            }
            fx_cx = w as f32 / 2.0 + sway;
            fx_cy = dy_f + dh as f32 * 0.13;
            orbit_rx = (dw as f32 * 0.62).clamp(17.0 * k, 32.0 * k);
            orbit_ry = (dh as f32 * 0.22).clamp(11.0 * k, 24.0 * k);
        } else {
            // ---------- блочный помощник (когда скина нет) ----------
            // ноги
            for side in [-1.0f32, 1.0] {
                let cx = 44.0 * k + side * 8.0 * k;
                let top = 80.0 * k + bob;
                let bot = 106.0 * k + bob;
                fill_shape(
                    &mut px, w,
                    (cx - 6.5 * k) as i32, top as i32, (cx + 6.5 * k) as i32, bot as i32,
                    |x, y| sd_roundrect(x, y, cx, (top + bot) / 2.0, 5.5 * k, (bot - top) / 2.0, 4.0 * k),
                    PANTS,
                    1.0,
                );
                fill_shape(
                    &mut px, w,
                    (cx - 7.0 * k) as i32, (bot - 4.0 * k) as i32, (cx + 7.0 * k) as i32, (bot + 3.5 * k) as i32,
                    |x, y| sd_roundrect(x, y, cx, bot, 6.5 * k, 3.6 * k, 3.0 * k),
                    SHOE,
                    1.0,
                );
            }
            // руки (капсулы), кисти — поверх всего в конце
            let (sl, sr) = ((26.0 * k, 58.0 * k + bob), (62.0 * k, 58.0 * k + bob));
            let le = (p.l_elbow.0 * k, p.l_elbow.1 * k + bob);
            let lh = (p.l_hand.0 * k, p.l_hand.1 * k + bob);
            let re = (p.r_elbow.0 * k, p.r_elbow.1 * k + bob);
            let rh = (p.r_hand.0 * k, p.r_hand.1 * k + bob);
            for (sh, el, ha) in [(sl, le, lh), (sr, re, rh)] {
                fill_shape(
                    &mut px, w,
                    0, 0, w - 1, h - 1,
                    |x, y| sd_capsule(x, y, sh.0, sh.1, el.0, el.1, 5.2 * k).min(sd_capsule(x, y, el.0, el.1, ha.0, ha.1, 4.6 * k)),
                    HOOD,
                    1.0,
                );
                fill_shape(
                    &mut px, w,
                    0, 0, w - 1, h - 1,
                    |x, y| sd_capsule(x, y, el.0, el.1, ha.0, ha.1, 4.6 * k) + 2.4 * k,
                    HOOD_D,
                    0.35,
                );
            }
            // торс
            let torso = |x: f32, y: f32| sd_roundrect(x, y, 44.0 * k, 67.5 * k + bob, 17.5 * k, 16.0 * k, 9.0 * k);
            fill_shape(&mut px, w, 0, 0, w - 1, h - 1, torso, HOOD, 1.0);
            stroke_shape(&mut px, w, 0, 0, w - 1, h - 1, torso, HOOD_D, 1.6 * k, 0.9);
            // карман «кенгуру»
            fill_shape(
                &mut px, w,
                (32.0 * k) as i32, (70.0 * k + bob) as i32, (56.0 * k) as i32, (82.0 * k + bob) as i32,
                |x, y| sd_roundrect(x, y, 44.0 * k, 76.0 * k + bob, 12.0 * k, 5.5 * k, 3.0 * k),
                HOOD_D,
                0.35,
            );
            // шея
            fill_shape(
                &mut px, w,
                (39.0 * k) as i32, (44.0 * k + bob) as i32, (49.0 * k) as i32, (54.0 * k + bob) as i32,
                |x, y| sd_roundrect(x, y, 44.0 * k, 49.0 * k + bob, 5.0 * k, 5.0 * k, 2.0 * k),
                SKIN_D,
                1.0,
            );
            // голова
            let hy = 31.0 * k + bob;
            fx_cy = hy;
            let head_sd = |x: f32, y: f32| sd_roundrect(x, y, 44.0 * k, hy, 18.5 * k, 16.5 * k, 8.5 * k);
            fill_shape(&mut px, w, 0, 0, w - 1, h - 1, head_sd, SKIN, 1.0);
            stroke_shape(&mut px, w, 0, 0, w - 1, h - 1, head_sd, SKIN_D, 1.6 * k, 0.85);
            // лицо: блуждающий взгляд + моргание + подмигивание
            let blink = blink_factor(t);
            let (lw, rw) = wink(t);
            let look = (t * 0.47).sin() * 1.1 * k; // глаза плавно смотрят по сторонам
            match mood {
                Mood::Dance => {
                    // закрытые «улыбающиеся» глаза-дужки
                    for ex in [37.5 * k, 50.5 * k] {
                        stroke_shape(
                            &mut px, w,
                            (ex - 3.0 * k) as i32, (hy - 4.5 * k) as i32, (ex + 3.0 * k) as i32, (hy + 1.0 * k) as i32,
                            |x, y| {
                                let d = ((x - ex).powi(2) + (y - (hy - 0.6 * k)).powi(2)).sqrt() - 2.6 * k;
                                if y < hy - 0.6 * k { d } else { 99.0 }
                            },
                            FACE,
                            1.3 * k,
                            0.9,
                        );
                    }
                }
                _ => {
                    for (ex, side) in [(37.5 * k, lw), (50.5 * k, rw)] {
                        let ex = ex + look;
                        let eh = 4.6 * k * blink * side;
                        fill_shape(
                            &mut px, w,
                            (ex - 2.3 * k) as i32, (hy - 6.0 * k) as i32, (ex + 2.3 * k) as i32, (hy + 4.0 * k) as i32,
                            |x, y| sd_roundrect(x, y, ex, hy - 1.2 * k, 2.0 * k, (eh / 2.0).max(0.35 * k), 1.0 * k),
                            FACE,
                            1.0,
                        );
                    }
                }
            }
            // выражение рта и бровей по настроению
            match mood {
                Mood::Worry => {
                    // брови домиком
                    fill_shape(
                        &mut px, w,
                        (31.0 * k) as i32, (hy - 10.0 * k) as i32, (43.0 * k) as i32, (hy - 3.0 * k) as i32,
                        |x, y| sd_capsule(x, y, 32.5 * k, hy - 9.0 * k, 41.5 * k, hy - 6.2 * k, 1.15 * k),
                        FACE,
                        0.9,
                    );
                    fill_shape(
                        &mut px, w,
                        (45.0 * k) as i32, (hy - 10.0 * k) as i32, (57.0 * k) as i32, (hy - 3.0 * k) as i32,
                        |x, y| sd_capsule(x, y, 55.5 * k, hy - 9.0 * k, 46.5 * k, hy - 6.2 * k, 1.15 * k),
                        FACE,
                        0.9,
                    );
                    // волнистый рот
                    stroke_shape(
                        &mut px, w,
                        (36.0 * k) as i32, (hy + 5.0 * k) as i32, (52.0 * k) as i32, (hy + 9.5 * k) as i32,
                        |x, y| {
                            let yy = hy + 7.2 * k + (x - 44.0 * k) * 0.55 + ((x - 44.0 * k) / 3.1 * k * 0.5).sin() * 1.6 * k;
                            (y - yy).abs() - 0.9 * k
                        },
                        FACE,
                        1.6 * k,
                        0.9,
                    );
                }
                Mood::Celeb | Mood::Dance => {
                    stroke_shape(
                        &mut px, w,
                        (33.0 * k) as i32, (hy + 2.0 * k) as i32, (55.0 * k) as i32, (hy + 12.5 * k) as i32,
                        |x, y| {
                            let d = ((x - 44.0 * k).powi(2) + (y - hy - 2.5 * k).powi(2)).sqrt() - 7.6 * k;
                            if y > hy + 3.0 * k { d } else { 99.0 }
                        },
                        FACE,
                        2.3 * k,
                        0.95,
                    );
                }
                Mood::Think => {
                    // бровь-домик с одной стороны (прищур) + спокойный рот
                    stroke_shape(
                        &mut px, w,
                        (49.0 * k) as i32, (hy - 9.0 * k) as i32, (57.0 * k) as i32, (hy - 5.5 * k) as i32,
                        |x, y| sd_capsule(x, y, 50.0 * k, hy - 8.4 * k, 56.0 * k, hy - 6.4 * k, 0.8 * k),
                        FACE,
                        1.5 * k,
                        0.85,
                    );
                    fill_shape(
                        &mut px, w,
                        (39.0 * k) as i32, (hy + 6.0 * k) as i32, (49.0 * k) as i32, (hy + 8.0 * k) as i32,
                        |x, y| sd_capsule(x, y, 40.0 * k, hy + 7.0 * k, 48.0 * k, hy + 7.0 * k, 0.85 * k),
                        FACE,
                        0.85,
                    );
                }
                _ => {
                    // спокойная дружелюбная улыбка
                    stroke_shape(
                        &mut px, w,
                        (37.0 * k) as i32, (hy + 3.0 * k) as i32, (51.0 * k) as i32, (hy + 10.0 * k) as i32,
                        |x, y| {
                            let d = ((x - 44.0 * k).powi(2) + (y - hy - 2.0 * k).powi(2)).sqrt() - 5.2 * k;
                            if y > hy + 3.5 * k { d } else { 99.0 }
                        },
                        FACE,
                        1.5 * k,
                        0.8,
                    );
                }
            }
            // кисти — поверх всего тела и головы (рукой у подбородка, радость, мах)
            for ha in [lh, rh] {
                fill_shape(
                    &mut px, w,
                    0, 0, w - 1, h - 1,
                    |x, y| sd_circle(x, y, ha.0, ha.1, 4.6 * k),
                    SKIN,
                    1.0,
                );
                stroke_shape(
                    &mut px, w,
                    0, 0, w - 1, h - 1,
                    |x, y| sd_circle(x, y, ha.0, ha.1, 4.6 * k),
                    SKIN_D,
                    1.2 * k,
                    0.8,
                );
            }
        }

        // ========== общий слой эффектов (скина и блочного) ==========
        // облачко над головой: фраза (событие/ответ ИИ) или «Думаю… Ns», пока ИИ соображает
        let bubble_text: Option<(String, (f32, f32, f32), (f32, f32, f32), u32)> = if !self.bubble_on {
            None
        } else if let Some((s, _)) = &self.line {
            Some((s.clone(), BUBBLE, BUBBLE_D, 0x003F2E1F)) // тёмный текст на светлом облачке
        } else if mood == Mood::Think {
            let secs = self.think_since.map(|s| now.duration_since(s).as_secs().min(59)).unwrap_or(0);
            let dots = [".", "..", "..."][(t * 1.4) as usize % 3];
            Some((format!("Думаю… {secs}с{dots}"), BUBBLE, BUBBLE_D, 0x003F2E1F))
        } else {
            None
        };
        if let Some((txt, fill, edge, text_col)) = bubble_text {
            // ширина по количеству символов (Segoe UI ~0.60 em) — без GDI-замера, нам нужна только рамка
            let fs = (9.5 * k).max(8.0) as i32;
            let est_w = (txt.chars().count() as f32 * fs as f32 * 0.60).ceil().max(30.0);
            let pad = 7.0 * k;
            let bx1 = 96.5 * k;
            let bx0 = (bx1 - est_w - pad * 2.0).max(49.0 * k);
            let by0 = 1.5 * k;
            let by1 = by0 + fs as f32 + 7.0 * k;
            fill_shape(
                &mut px, w,
                bx0 as i32, by0 as i32, bx1 as i32, by1 as i32,
                |x, y| sd_roundrect(x, y, (bx0 + bx1) / 2.0, (by0 + by1) / 2.0, (bx1 - bx0) / 2.0, (by1 - by0) / 2.0, 5.5 * k),
                fill,
                0.96,
            );
            stroke_shape(
                &mut px, w,
                bx0 as i32, by0 as i32, bx1 as i32, by1 as i32,
                |x, y| sd_roundrect(x, y, (bx0 + bx1) / 2.0, (by0 + by1) / 2.0, (bx1 - bx0) / 2.0, (by1 - by0) / 2.0, 5.5 * k),
                edge,
                1.25 * k,
                0.9,
            );
            // хвостик из двух точек к голове
            for (tx, ty, r) in [(54.0 * k, by1 + 4.0 * k, 2.1 * k), (47.5 * k, by1 + 8.5 * k, 1.4 * k)] {
                fill_shape(
                    &mut px, w,
                    (tx - r) as i32, (ty - r) as i32, (tx + r) as i32, (ty + r) as i32,
                    |x, y| sd_circle(x, y, tx, ty, r),
                    fill,
                    0.96,
                );
            }
            self.text_cmds.push(TextCmd {
                s: txt,
                x: bx0 as i32 + (pad / 2.0) as i32,
                y: by0 as i32,
                w: (bx1 - bx0 - pad).max(20.0) as i32,
                h: (by1 - by0) as i32,
                size: fs,
                weight: 600,
                color: text_col,
                align: DT_CENTER,
            });
        }
        // капля пота + «FPS N», когда игра просела
        if mood == Mood::Worry {
            let pulse = 0.75 + 0.25 * (t * 3.0).sin();
            let dx0 = 61.5 * k;
            let dy0 = fx_cy - 5.0 * k;
            fill_shape(
                &mut px, w,
                (dx0 - 3.0 * k) as i32, (dy0 - 6.5 * k) as i32, (dx0 + 3.0 * k) as i32, (dy0 + 3.5 * k) as i32,
                |x, y| sd_circle(x, y, dx0, dy0, 2.7 * k).min(sd_capsule(x, y, dx0, dy0 - 6.2 * k, dx0, dy0 - 1.0 * k, 1.05 * k)),
                (150.0, 216.0, 255.0),
                0.92 * pulse,
            );
            let s = fps.map(|f| format!("FPS {f}")).unwrap_or_else(|| "FPS !".into());
            let fs = (9.0 * k).max(8.0) as i32;
            let tw = s.chars().count() as f32 * fs as f32 * 0.60;
            let bx1 = 96.5 * k;
            let bx0 = (bx1 - tw - 10.0 * k).max(56.0 * k);
            let by0 = 0.0;
            let by1 = 13.5 * k;
            fill_shape(
                &mut px, w,
                bx0 as i32, by0 as i32, bx1 as i32, by1 as i32,
                |x, y| sd_roundrect(x, y, (bx0 + bx1) / 2.0, (by0 + by1) / 2.0, (bx1 - bx0) / 2.0, (by1 - by0) / 2.0, 5.5 * k),
                (30.0, 34.0, 48.0),
                0.9,
            );
            stroke_shape(
                &mut px, w,
                bx0 as i32, by0 as i32, bx1 as i32, by1 as i32,
                |x, y| sd_roundrect(x, y, (bx0 + bx1) / 2.0, (by0 + by1) / 2.0, (bx1 - bx0) / 2.0, (by1 - by0) / 2.0, 5.5 * k),
                AMBER,
                1.3 * k,
                0.95,
            );
            self.text_cmds.push(TextCmd {
                s,
                x: bx0 as i32 + 2,
                y: by0 as i32,
                w: (bx1 - bx0) as i32 - 4,
                h: (by1 - by0) as i32,
                size: fs,
                weight: 700,
                color: 0x0082D6FF, // #FFD682 в COLORREF (BGR)
                align: DT_CENTER,
            });
            fill_shape(
                &mut px, w,
                (51.0 * k) as i32, (11.0 * k) as i32, (58.0 * k) as i32, (18.0 * k) as i32,
                |x, y| sd_circle(x, y, 54.5 * k, 14.5 * k, 2.3 * k),
                (30.0, 34.0, 48.0),
                0.9,
            );
        }
        // праздник: звёзды по орбите + волна-кольцо
        if self.fx_on && mood == Mood::Celeb {
            let phase = (t * 1.15) % 1.0;
            let rr = (9.0 + phase * 26.0) * k;
            let ring_a = (1.0 - phase) * 0.5;
            if ring_a > 0.03 {
                stroke_shape(
                    &mut px, w,
                    (fx_cx - rr - 2.0 * k) as i32, (fx_cy - rr - 2.0 * k) as i32, (fx_cx + rr + 2.0 * k) as i32, (fx_cy + rr + 2.0 * k) as i32,
                    |x, y| sd_circle(x, y, fx_cx, fx_cy + 2.0 * k, rr),
                    (255.0, 226.0, 140.0),
                    2.1 * k,
                    ring_a,
                );
            }
            for i in 0..7u32 {
                let a0 = t * 2.3 + i as f32 * std::f32::consts::TAU / 7.0;
                let sx = fx_cx + a0.cos() * orbit_rx;
                let sy = fx_cy + a0.sin() * orbit_ry;
                let pulse = 0.55 + 0.45 * (t * 3.1 + i as f32 * 1.9).sin();
                if pulse <= 0.12 {
                    continue;
                }
                glow_circle(&mut px, w, h, sx, sy, 5.0 * k, (255.0, 224.0, 130.0), pulse * 0.8);
                fill_shape(
                    &mut px, w,
                    (sx - 5.0 * k) as i32, (sy - 6.5 * k) as i32, (sx + 5.0 * k) as i32, (sy + 6.5 * k) as i32,
                    |x, y| star_shape(x, y, sx, sy, 3.4 * k),
                    (255.0, 240.0, 170.0),
                    pulse,
                );
            }
        }
        // танец: всплывающие ноты по бокам
        if self.fx_on && mood == Mood::Dance {
            for side in [-1.0f32, 1.0] {
                let ph = (t * 0.75 + if side < 0.0 { 0.0 } else { 0.5 }) % 1.0;
                let yy = fx_cy + 34.0 * k - ph * 44.0 * k;
                let xx = fx_cx + side * (24.0 * k + (t * 2.0 + side * 3.0).sin() * 2.2 * k);
                let alpha = (1.0 - ph).powf(1.3) * (ph / 0.18).clamp(0.0, 1.0);
                if alpha <= 0.03 {
                    continue;
                }
                let r = 3.4 * k;
                fill_shape(
                    &mut px, w,
                    (xx - 2.0 * r) as i32, (yy - 3.2 * r) as i32, (xx + 2.6 * r) as i32, (yy + r) as i32,
                    |x, y| {
                        sd_circle(x, y, xx - r * 0.35, yy, r * 0.66)
                            .min(sd_capsule(x, y, xx + r * 0.25, yy, xx + r * 0.25, yy - r * 2.3, r * 0.16))
                            .min(sd_capsule(x, y, xx + r * 0.25, yy - r * 2.3, xx + r * 1.75, yy - r * 1.6, r * 0.16))
                    },
                    (250.0, 250.0, 255.0),
                    alpha,
                );
            }
        }
        // мерцание: редкие звёздочки вокруг персонажа в спокойном режиме
        if self.fx_on && (mood == Mood::Idle || mood == Mood::Wave) {
            for slot in 0..2u32 {
                let cycle = 5.3 + slot as f32 * 3.1;
                let local = (t + slot as f32 * 2.65) % cycle;
                if local < 1.25 {
                    let seed = ((t / cycle) as u32).wrapping_mul(2654435761).wrapping_add(slot.wrapping_add(7));
                    let ang = (seed % 628) as f32 / 100.0;
                    let rad = (16.0 + (seed % 40) as f32) * k;
                    let sx = fx_cx + ang.cos() * rad;
                    let sy = fx_cy + ang.sin() * rad * 1.35;
                    let u = local / 1.25;
                    let alpha = (u * std::f32::consts::PI).sin();
                    glow_circle(&mut px, w, h, sx, sy, 3.2 * k, (200.0, 220.0, 255.0), alpha * 0.65);
                    fill_shape(
                        &mut px, w,
                        (sx - 3.4 * k) as i32, (sy - 4.6 * k) as i32, (sx + 3.4 * k) as i32, (sy + 4.6 * k) as i32,
                        |x, y| star_shape(x, y, sx, sy, 2.3 * k),
                        (215.0, 232.0, 255.0),
                        alpha,
                    );
                }
            }
        }
        // «салют» при смене эмоции — разлетающиеся звёздочки
        if self.fx_on {
            if let Some(bs) = burst {
                if bs < 1.1 {
                let u = (bs / 1.1).clamp(0.0, 1.0);
                let ease = 1.0 - (1.0 - u).powi(3);
                let alpha = (1.0 - u).powf(1.35);
                let cy = fx_cy - 2.0 * k;
                for i in 0..9u32 {
                    let ang = i as f32 * std::f32::consts::TAU / 9.0 + 0.42;
                    let dist = (7.0 + ease * 30.0) * k;
                    let sx = fx_cx + ang.cos() * dist;
                    let sy = cy + ang.sin() * dist * 0.85;
                    glow_circle(&mut px, w, h, sx, sy, 3.0 * k, (255.0, 226.0, 140.0), alpha * 0.7);
                    fill_shape(
                        &mut px, w,
                        (sx - 3.0 * k) as i32, (sy - 4.0 * k) as i32, (sx + 3.0 * k) as i32, (sy + 4.0 * k) as i32,
                        |x, y| star_shape(x, y, sx, sy, 2.15 * k * (1.0 - u * 0.35)),
                        (255.0, 238.0, 176.0),
                        alpha,
                    );
                }
            }
        }
        }
        // плашка с текущим FPS внизу
        if let Some(f) = fps {
            let s = format!("FPS {f}");
            let fs = (8.5 * k).max(8.0) as i32;
            let tw = s.chars().count() as f32 * fs as f32 * 0.62 + 10.0 * k;
            let x0 = (44.0 * k - tw / 2.0) as i32;
            let y0 = (124.0 * k) as i32;
            let x1 = (x0 as f32 + tw) as i32;
            let y1 = y0 + (9.5 * k) as i32;
            let col = if f < 45 { AMBER } else { GREEN };
            fill_shape(
                &mut px, w,
                x0, y0, x1, y1,
                |x, y| sd_roundrect(x, y, (x0 + x1) as f32 / 2.0, (y0 + y1) as f32 / 2.0, tw / 2.0, (y1 - y0) as f32 / 2.0, (y1 - y0) as f32 / 2.0),
                (20.0, 24.0, 34.0),
                0.88,
            );
            self.text_cmds.push(TextCmd {
                s,
                x: x0,
                y: y0,
                w: x1 - x0,
                h: y1 - y0,
                size: fs,
                weight: 700,
                color: (col.0 as u32) | ((col.1 as u32) << 8) | ((col.2 as u32) << 16),
                align: DT_CENTER,
            });
        }
        (w, h)
    }
}

impl Drop for Assistant {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
        if let Some(j) = self.thread.take() {
            let _ = j.join();
        }
    }
}

/// Поток помощника: своё окно + свои кадры на ~60 FPS.
/// timeBeginPeriod(1) — чтобы sleep был точным, а не «15.6 мс по умолчанию».
unsafe fn thread_entry(hinst_i: isize, shared: Arc<Mutex<Shared>>, hwnd: Arc<AtomicIsize>, stop: Arc<AtomicBool>) {
    let _ = timeBeginPeriod(1);
    let hinst = hinst_i as windows_sys::Win32::Foundation::HINSTANCE;
    // класс регистрируем здесь же; повторная регистрация не опасна (та же оконная процедура)
    let cls = gfx::wide("AutoClickerAssistant");
    let mut wc: WNDCLASSEXW = std::mem::zeroed();
    wc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
    wc.lpfnWndProc = Some(proc);
    wc.hInstance = hinst;
    wc.lpszClassName = cls.as_ptr();
    RegisterClassExW(&wc);
    let title = gfx::wide("Помощник автокликера");
    let wnd = CreateWindowExW(
        WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        cls.as_ptr(),
        title.as_ptr(),
        WS_POPUP,
        0,
        0,
        1,
        1,
        null_mut(),
        null_mut(),
        hinst,
        null_mut(),
    );
    if wnd.is_null() {
        // без окна — тихо выходим, основное приложение работает дальше
        let _ = timeEndPeriod(1);
        return;
    }
    hwnd.store(wnd as isize, Relaxed);
    let t0 = Instant::now();
    let mut core = Core::new(t0, wnd);
    'main: loop {
        // забираем сообщения своего окна, иначе очередь забьётся и WM_NCHITTEST не обработается
        let mut msg: MSG = std::mem::zeroed();
        loop {
            let got = PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE);
            if got == 0 {
                break;
            }
            if msg.message == WM_QUIT {
                break 'main;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        if stop.load(Relaxed) {
            break;
        }
        let snap = shared.lock().ok().map(|g| g.clone());
        if let Some(s) = snap {
            core.render_tick(s);
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    drop(core);
    unsafe {
        DestroyWindow(wnd);
    }
    let _ = timeEndPeriod(1);
}

/// Плотная граница непрозрачной части картинки (скин Roblox может лежать на прозрачном холсте с полями).
fn tight_bbox(img: &gfx::Img) -> (i32, i32, i32, i32) {
    let (mut x0, mut y0, mut x1, mut y1) = (img.w, img.h, -1i32, -1i32);
    for y in 0..img.h {
        for x in 0..img.w {
            if img.px[(y * img.w + x) as usize] >> 24 > 8 {
                if x < x0 {
                    x0 = x;
                }
                if x > x1 {
                    x1 = x;
                }
                if y < y0 {
                    y0 = y;
                }
                if y > y1 {
                    y1 = y;
                }
            }
        }
    }
    if x1 < 0 {
        return (0, 0, img.w.max(1), img.h.max(1));
    }
    (x0, y0, x1 - x0 + 1, y1 - y0 + 1)
}
