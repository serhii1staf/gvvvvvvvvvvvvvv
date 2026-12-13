//! ИИ-монтаж: программа просматривает ВСЮ запись (несколько кадров в секунду): движение, вспышки,
//! изменения в ленте убийств и надписях; самые важные кадры смотрит ИИ (что происходит: убийство,
//! смерть, бой, меню…); по идее пользователя ИИ составляет план (куски, порядок, подписи, переходы,
//! наезды камеры и повторы), а программа собирает ролик через Windows.Media.Editing.
//! Всё в отдельном потоке; ход работы виден вживую в чате ИИ-помощника (панель с кадрами).

use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows::Foundation::{Rect, TimeSpan};
use windows::Media::Editing::{BackgroundAudioTrack, MediaClip, MediaComposition, MediaOverlay, MediaOverlayLayer};
use windows::Storage::StorageFile;
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::*;

use crate::ai::{self, Role};
use crate::clipedit::{self, TICKS};
use crate::gfx::{self, Img};
use crate::{ffmpeg, music};

static BUSY: AtomicBool = AtomicBool::new(false);
static DONE: Mutex<Option<PathBuf>> = Mutex::new(None);

pub fn busy() -> bool {
    BUSY.load(Relaxed)
}

/// Готовый ролик (один раз) — окно обновит список записей.
pub fn take_done() -> Option<PathBuf> {
    DONE.lock().ok().and_then(|mut g| g.take())
}

fn note(s: impl Into<String>) {
    ai::push(Role::Note, s);
}

// ---------- живой просмотр: что программа и ИИ делают прямо сейчас ----------

/// Метка на шкале: 1 — бой/движение, 2 — убийство, 3 — смерть, 4 — победа, 5 — изменилась лента/надпись.
pub const MK_FIGHT: u8 = 1;
pub const MK_KILL: u8 = 2;
pub const MK_DEATH: u8 = 3;
pub const MK_WIN: u8 = 4;
pub const MK_HUD: u8 = 5;

#[derive(Clone, Default)]
pub struct Live {
    /// этап: «Смотрю запись», «ИИ смотрит кадры 9–16 из 96», «Собираю видео»…
    pub stage: String,
    /// что видно/что решил ИИ
    pub detail: String,
    /// кадр, который программа смотрит сейчас
    pub frame: Option<Img>,
    /// кадры, которые сейчас смотрит ИИ, и что он про них сказал (вид метки, 0 — ещё думает)
    pub sheet: Vec<(Img, u8)>,
    /// 0..1
    pub progress: f32,
    /// общая длина всех записей, с
    pub total: f64,
    /// активность по всей записи: (секунда, 0..10)
    pub activity: Vec<(f64, u8)>,
    /// найденные моменты: (секунда, вид)
    pub marks: Vec<(f64, u8)>,
    /// куски, которые вошли в ролик
    pub plan: Vec<(f64, f64)>,
    pub done: bool,
    /// что ИИ сказал про каждый кадр из `sheet` (коротко, «убийство: Eliminated»)
    pub sheet_notes: Vec<String>,
    /// где на общей шкале кадры, которые ИИ смотрит сейчас
    pub look: Vec<f64>,
    /// выстрелы игрока (по мышке во время записи), секунды общей шкалы
    pub shots: Vec<f64>,
    /// найденное: (секунда общей шкалы, вид, что это)
    pub found: Vec<(f64, u8, String)>,
    /// с какого момента идёт монтаж
    pub started: Option<Instant>,
}

pub static LIVE: Mutex<Option<Live>> = Mutex::new(None);
static LAST_PAINT: Mutex<Option<Instant>> = Mutex::new(None);

/// Обновить панель; `now` — перерисовать сразу (иначе не чаще ~12 раз в секунду).
fn live(now: bool, f: impl FnOnce(&mut Live)) {
    if let Ok(mut g) = LIVE.lock() {
        f(g.get_or_insert_with(Live::default));
    }
    let paint = now
        || LAST_PAINT.lock().map_or(true, |mut t| {
            // перерисовка окна — не чаще ~6 раз в секунду (окно тяжёлое, иначе лагает)
            let go = t.is_none_or(|x| x.elapsed() >= Duration::from_millis(160));
            if go {
                *t = Some(Instant::now());
            }
            go
        });
    if paint {
        ai::notify();
    }
}

/// Показывать ли панель монтажа в чате.
pub fn live_visible() -> bool {
    LIVE.lock().map(|g| g.is_some()).unwrap_or(false)
}

/// Спрятать панель (новый вопрос в чате / «Очистить чат»), если монтаж не идёт.
pub fn hide_live() {
    if !busy() {
        if let Ok(mut g) = LIVE.lock() {
            *g = None;
        }
    }
}

pub fn start(cfg: ai::Cfg, files: Vec<PathBuf>, idea: String) {
    if files.is_empty() {
        note("⚠ Нет записей для монтажа — сначала запиши игру (вкладка «Запись»).");
        return;
    }
    if BUSY.swap(true, Relaxed) {
        note("Я уже монтирую ролик — дождись, пожалуйста, конца.");
        return;
    }
    if let Ok(mut g) = LIVE.lock() {
        *g = Some(Live { stage: "Открываю записи…".into(), started: Some(Instant::now()), ..Default::default() });
    }
    if let Ok(mut c) = ai::CALLS.lock() {
        c.clear();
    }
    let _ = std::thread::Builder::new().name("montage".into()).spawn(move || {
        // пониженный приоритет: монтаж не должен отнимать время у игры и окна
        unsafe {
            windows_sys::Win32::System::Threading::SetThreadPriority(
                windows_sys::Win32::System::Threading::GetCurrentThread(),
                windows_sys::Win32::System::Threading::THREAD_PRIORITY_BELOW_NORMAL,
            );
        }
        match run(&cfg, &files, &idea) {
            Ok(p) => {
                let name = p.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
                note(format!(
                    "✓ Монтаж готов: «{name}». Он первый в списке во вкладке «Запись» — нажми на него, чтобы посмотреть. \
                     Не понравилось — опиши, что поменять, и я соберу заново."
                ));
                live(true, |l| {
                    l.stage = format!("✓ Готово: «{name}»");
                    l.detail = "Ролик — первый в списке во вкладке «Запись». Не понравилось — напиши, что поменять.".into();
                    l.progress = 1.0;
                    l.done = true;
                    l.sheet.clear();
                    l.look.clear();
                });
                if let Ok(mut d) = DONE.lock() {
                    *d = Some(p);
                }
            }
            Err(e) => {
                note(format!("⚠ Монтаж не получился: {e}"));
                live(true, |l| {
                    l.stage = "⚠ Монтаж не получился".into();
                    l.detail = e.clone();
                    l.done = true;
                });
            }
        }
        BUSY.store(false, Relaxed);
        ai::notify();
    });
}

/// Момент записи: что там происходит.
#[derive(Clone)]
struct Moment {
    file: usize,
    t: f64,
    event: String,
    score: i32,
    note: String,
}

#[derive(Clone)]
struct Seg {
    file: usize,
    a: f64,
    b: f64,
    caption: String,
    tr: String,
    /// секунда главного момента внутри куска
    focus: Option<f64>,
    /// none | zoom | replay
    effect: String,
    /// убийства внутри куска — на каждом короткий наезд камеры
    hits: Vec<f64>,
}

struct Plan {
    title: String,
    subtitle: String,
    segs: Vec<Seg>,
    outro: String,
    /// музыка: drive | phonk | chill | none | имя своего трека из папки «Музыка»
    music: String,
}

/// Кадр из просмотра всей записи.
struct Scan {
    file: usize,
    t: f64,
    /// весь кадр 48×27
    sig: Vec<u8>,
    /// правый верх (лента убийств) 32×16
    feed: Vec<u8>,
    /// низ центра (надписи «Eliminated», «+100») 32×12
    mid: Vec<u8>,
    bright: f32,
}

/// Серый «отпечаток» области кадра (доли ширины/высоты), усреднение по клеткам.
fn region(img: &Img, x0: f32, y0: f32, x1: f32, y1: f32, w: i32, h: i32) -> Vec<u8> {
    let (ax, ay) = ((img.w as f32 * x0) as i32, (img.h as f32 * y0) as i32);
    let (bx, by) = (((img.w as f32 * x1) as i32).max(ax + 1), ((img.h as f32 * y1) as i32).max(ay + 1));
    let mut v = Vec::with_capacity((w * h) as usize);
    for cy in 0..h {
        let (ya, yb) = (ay + (by - ay) * cy / h, (ay + (by - ay) * (cy + 1) / h).max(ay + (by - ay) * cy / h + 1));
        for cx in 0..w {
            let (xa, xb) = (ax + (bx - ax) * cx / w, (ax + (bx - ax) * (cx + 1) / w).max(ax + (bx - ax) * cx / w + 1));
            let (mut s, mut n) = (0u32, 0u32);
            let mut y = ya;
            while y < yb.min(img.h) {
                let mut x = xa;
                while x < xb.min(img.w) {
                    let p = img.px[(y * img.w + x) as usize];
                    s += ((p & 0xFF) * 3 + ((p >> 8) & 0xFF) * 6 + ((p >> 16) & 0xFF)) / 10;
                    n += 1;
                    x += 1;
                }
                y += 1;
            }
            v.push((s / n.max(1)) as u8);
        }
    }
    v
}

fn diff(a: &[u8], b: &[u8]) -> f32 {
    if a.is_empty() || a.len() != b.len() {
        return 0.0;
    }
    let d: u64 = a.iter().zip(b).map(|(x, y)| (*x as i32 - *y as i32).unsigned_abs() as u64).sum();
    d as f32 / a.len() as f32
}

fn fmt_t(s: f64) -> String {
    let s = s.max(0.0);
    format!("{}:{:04.1}", (s / 60.0) as i64, s % 60.0)
}

/// Img → JPEG (для отправки ИИ).
fn jpeg(img: &Img, maxw: i32) -> Option<Vec<u8>> {
    let small = if img.w > maxw { img.fit(maxw, maxw) } else { img.clone() };
    let mut rgb = Vec::with_capacity((small.w * small.h * 3) as usize);
    for p in &small.px {
        rgb.extend_from_slice(&[(p & 0xFF) as u8, ((p >> 8) & 0xFF) as u8, ((p >> 16) & 0xFF) as u8]);
    }
    let mut out = Vec::new();
    jpeg_encoder::Encoder::new(&mut out, 72)
        .encode(&rgb, small.w as u16, small.h as u16, jpeg_encoder::ColorType::Rgb)
        .ok()?;
    Some(out)
}

/// Вырезать JSON из ответа ИИ (он любит оборачивать в ```json … ``` и пояснения).
fn json_part(t: &str, open: char, close: char) -> Option<serde_json::Value> {
    let a = t.find(open)?;
    let b = t.rfind(close)?;
    if b <= a {
        return None;
    }
    serde_json::from_str(&t[a..=b]).ok()
}

/// Запрос к ИИ с повтором, если бесплатный сервер просит подождать.
fn ask(cfg: &ai::Cfg, system: &str, user: &str, images: &[Vec<u8>], max_tokens: u32) -> Result<String, String> {
    let mut last = String::new();
    // ошибка — не останавливаемся: модели перебираются по кругу (у каждой свой лимит), ждём и пробуем снова
    let tries = 6;
    for attempt in 0..tries {
        match ai::complete(cfg, system, user, images, max_tokens) {
            Ok(t) => return Ok(t),
            Err(e) => {
                let fatal = e.contains("нужен ключ");
                last = e;
                if fatal || attempt + 1 == tries {
                    break;
                }
                let wait = [8u64, 15, 25, 35, 45][attempt];
                let why: String = last.chars().take(90).collect();
                live(true, |l| {
                    l.detail = format!("Модель не ответила ({why}) — переключаюсь на другую и продолжаю через {wait} с · попытка {} из {tries}", attempt + 2)
                });
                std::thread::sleep(Duration::from_secs(wait));
            }
        }
    }
    Err(last)
}

const SEE: &str = "Ты — монтажёр игровых видео. Тебе дают кадры из записи игры (чаще всего Roblox, часто шутеры). \
По каждому кадру определи, что происходит. Смотри на ленту убийств (kill feed, обычно справа сверху), надписи вроде \
«Eliminated», «Killed», «You killed», «+100», «Headshot», «Victory», экран смерти, «You died», «Respawn», камеру на \
убийце, попадания, взрывы, стрельбу, прицеливание, меню и загрузку. ВАЖНО: kill — только если убил САМ игрок, \
который записывал (надпись по центру/снизу экрана: «Eliminated», «You killed», «+100», «Headshot», маркер попадания, \
или в ленте его ник слева). Строчка в ленте про ЧУЖОЕ убийство — это other. death — убили самого игрока (экран \
смерти, «You died», «Killed by», серый/красный экран, камера показывает убийцу, обратный отсчёт возрождения). \
В note пиши только то, что точно видно; не выдумывай технику, оружие и предметы. \
Ответь ТОЛЬКО JSON-массивом без пояснений: \
[{\"i\": номер кадра, \"event\": \"kill|death|fight|shoot|explosion|win|menu|walk|other\", \"score\": 0-10 (насколько \
момент зрелищный для монтажа), \"note\": \"3–8 слов по-русски, что видно (если есть надпись — процитируй)\"}]";

const PLAN: &str = "Ты — профессиональный монтажёр коротких игровых роликов (TikTok, YouTube Shorts). Программа \
просмотрела всю запись и дала тебе: список моментов (что нашёл ИИ на кадрах и где менялась лента убийств) и \
активность по секундам. Собери план монтажа по идее пользователя. Ответь ТОЛЬКО JSON-объектом без пояснений: \
{\"title\": \"заголовок на заставке (до 28 символов) или пусто\", \"subtitle\": \"подзаголовок (до 40 символов) или пусто\", \
\"segments\": [{\"file\": номер записи с 1, \"start\": секунды, \"end\": секунды, \"focus\": секунда главного момента внутри \
куска, \"caption\": \"подпись до 32 символов или пусто\", \"transition\": \"cut|flash|fade\", \"effect\": \"none|zoom|replay\"}], \
\"outro\": \"финальная надпись или пусто\", \"music\": \"drive|phonk|chill|none или имя трека из списка «Свои треки»\"}. \
Музыка: drive — энергичная электроника (по умолчанию для нарезки убийств), phonk — фонк с ковбеллом (агрессивно, дрифт, \
«жёстко»), chill — спокойный lo-fi; none — только если просят без музыки; если пользователь просит свою музыку или \
называет трек из списка «Свои треки» — впиши имя файла. Куски режутся в такт музыке, на убийствах — замедление и наезд. \
Правила: делай РОВНО то, что просит идея, и НИЧЕГО сверх неё — никаких своих кусков, текстов и эффектов: если идея \
про моменты/убийства/хайлайты — бери их (обычно 5–20 кусков, а не один длинный кусок), если идея простая (только \
переходы, стиль, длина, музыка) — просто сделай её на выбранных кусках, не добавляя события; кусок 1,5–8 с и только внутри длительности записи; вокруг убийства — 2–3 с до и 1–1,5 с после; \
zoom — резкий наезд камеры в момент focus (хорошо для убийств), replay — повтор лучшего момента (не больше 2 на \
ролик); flash — перед эффектными моментами, fade — смена сцены, cut — обычная склейка; подписи короткие и живые, \
не на каждом куске, СТРОГО на том языке, на котором написана идея пользователя (любой язык); общая длина — как \
просит пользователь, иначе 20–60 с (если моментов много — до 90 с); меню, загрузку и экран смерти не бери; \
моменты, где УБИВАЮТ игрока (death), НЕ бери вообще, если пользователь сам не просит смерти/фейлы — заканчивай кусок \
до смерти; куски, наезды (zoom/replay) и эффекты — только если идея про моменты или просит эффекты; если идея \
простая — переходы и музыка, без зумов на убийства; подписи и outro — только если пользователь просит текст, иначе пусто; в подписях только факты из списка \
моментов (убийство, серия, победа) — НЕ выдумывай технику, оружие, предметы; никаких «подпишись», «лайк», «канал»; \
shot — выстрел без убийства (промах): такие куски не бери, если убийств хватает; заставку (title) — только если \
пользователь просит; порядок — по времени, если идея не просит другого; куски НЕ должны пересекаться (если убийства идут подряд — \
один кусок на серию или куски встык: конец одного = начало следующего).";

fn kind_of(event: &str) -> u8 {
    match event {
        "kill" => MK_KILL,
        "death" => MK_DEATH,
        "win" => MK_WIN,
        "fight" | "shoot" | "explosion" => MK_FIGHT,
        _ => 0,
    }
}

fn run(cfg: &ai::Cfg, files: &[PathBuf], idea: &str) -> Result<PathBuf, String> {
    // 1. открыть записи
    let mut opened = Vec::new();
    for p in files {
        let o = clipedit::open(p).map_err(|e| {
            format!("не открылась запись {}: {}", p.file_name().map(|n| n.to_string_lossy()).unwrap_or_default(), e.message())
        })?;
        opened.push(o);
    }
    // движок красивой сборки качается (один раз) параллельно с просмотром записи
    let ff_job = std::thread::Builder::new().name("ffmpeg".into()).spawn(ffmpeg::ensure).ok();
    let durs: Vec<f64> = opened.iter().map(|o| o.dur as f64 / TICKS as f64).collect();
    let total: f64 = durs.iter().sum();
    if total < 1.0 {
        return Err(format!("записи слишком короткие ({total:.2} с)"));
    }
    // где начинается каждая запись на общей шкале
    let mut off = vec![0f64; durs.len()];
    for i in 1..durs.len() {
        off[i] = off[i - 1] + durs[i - 1];
    }

    // выстрелы, которые программа запомнила во время записи (ЛКМ в игре): после выстрела и ищем убийства.
    // Серия: выстрелы подряд с паузой меньше 0,9 с — (запись, первый, последний, сколько)
    let mut bursts: Vec<(usize, f64, f64, usize)> = Vec::new();
    for (fi, p) in files.iter().enumerate() {
        let mk = crate::rec::load_marks(p);
        for &(t, _) in mk.iter().filter(|m| m.1 == crate::rec::MARK_SHOT && m.0 >= 0.0 && m.0 < durs[fi]) {
            match bursts.last_mut() {
                Some(b) if b.0 == fi && t - b.2 < 0.9 => {
                    b.2 = t;
                    b.3 += 1;
                }
                _ => bursts.push((fi, t, t, 1)),
            }
        }
    }
    let shots_n: usize = bursts.iter().map(|b| b.3).sum();
    if shots_n > 0 {
        note(format!(
            "🎯 Во время записи ты стрелял {shots_n} раз ({} серий) — проверю каждый выстрел: было ли после него убийство.",
            bursts.len()
        ));
    } else {
        note(
            "В этой записи нет отметок выстрелов (записана до версии 2.18, или это склейка/обрезка) — ищу убийства только по \
             кадрам. Новые записи программа помечает сама: где ты стрелял — там и ищу убийства.",
        );
    }
    live(true, |l| l.shots = bursts.iter().map(|b| off[b.0] + b.1).collect());

    // 2. просмотр ВСЕЙ записи: чем гуще кадры, тем точнее поймём начало перестрелки и сам момент убийства.
    //    ~2000 кадров на любое видео: у часовой записи — 1 кадр в 1,8 с (было 6 с); короткие ролики — до 2 fps
    let rate = (2000.0 / total).min(2.0);
    let mut shots: Vec<(usize, f64)> = Vec::new();
    for (fi, d) in durs.iter().enumerate() {
        let n = ((d * rate).round() as usize).max(2);
        for k in 0..n {
            shots.push((fi, (k as f64 + 0.5) * d / n as f64));
        }
    }
    note(format!(
        "🎬 Начинаю монтаж: {} запис{}, всего {}. Просматриваю всю запись ({} кадров) — движение, вспышки, лента убийств…",
        files.len(),
        if files.len() == 1 { "ь" } else { "и" },
        fmt_t(total),
        shots.len()
    ));
    live(true, |l| {
        l.total = total;
        l.stage = format!("Просматриваю запись: 0 из {} кадров", shots.len());
    });
    let mut scans: Vec<Scan> = Vec::with_capacity(shots.len());
    for (k, &(fi, t)) in shots.iter().enumerate() {
        // кадры достаёт видеокарта — делаем паузу (половину времени кадра), чтобы окно, плеер и игра не лагали
        let t_frame = Instant::now();
        let got = clipedit::thumb_w(&opened[fi], (t * TICKS as f64) as i64, 320);
        std::thread::sleep((t_frame.elapsed() / 2).clamp(Duration::from_millis(4), Duration::from_millis(60)));
        let Ok(img) = got else { continue };
        let sig = region(&img, 0.0, 0.0, 1.0, 1.0, 48, 27);
        let bright = sig.iter().map(|v| *v as f32).sum::<f32>() / sig.len().max(1) as f32;
        let sc = Scan {
            file: fi,
            t,
            feed: region(&img, 0.62, 0.0, 1.0, 0.34, 32, 16),
            mid: region(&img, 0.25, 0.55, 0.75, 0.85, 32, 12),
            sig,
            bright,
        };
        // активность этого кадра — для шкалы на панели
        let act = scans
            .last()
            .filter(|p| p.file == fi)
            .map_or(0.0, |p| diff(&p.sig, &sc.sig));
        scans.push(sc);
        let g = off[fi] + t;
        let last = k + 1 == shots.len();
        live(last, |l| {
            l.stage = format!("Просматриваю запись: {} из {} кадров", k + 1, shots.len());
            l.detail = format!("запись {} · {}", fi + 1, fmt_t(t));
            l.progress = 0.35 * (k + 1) as f32 / shots.len() as f32;
            l.activity.push((g, (act / 4.0).clamp(0.0, 10.0) as u8));
            l.frame = Some(img);
        });
    }
    if scans.len() < 2 {
        return Err("не получилось достать кадры из видео".into());
    }

    // 3. оценки: движение (весь кадр), лента/надписи (меняются сильнее, чем весь кадр — значит событие)
    let n = scans.len();
    let mut motion = vec![0f32; n];
    let mut hud = vec![0f32; n];
    let mut flash = vec![0f32; n];
    for i in 1..n {
        if scans[i].file == scans[i - 1].file {
            motion[i] = diff(&scans[i].sig, &scans[i - 1].sig);
            let f = diff(&scans[i].feed, &scans[i - 1].feed);
            let m = diff(&scans[i].mid, &scans[i - 1].mid);
            hud[i] = (f.max(m) - motion[i] * 0.9).max(0.0);
            flash[i] = (scans[i].bright - scans[i - 1].bright).abs();
        }
    }
    let pct = |v: &[f32], q: f32| -> f32 {
        let mut s = v.to_vec();
        s.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        s[((s.len() - 1) as f32 * q) as usize]
    };
    let mut sorted = motion.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let rank = |m: f32| -> i32 {
        let pos = sorted.iter().filter(|x| **x < m).count() as f32 / sorted.len().max(1) as f32;
        (pos * 10.0).round() as i32
    };
    let hud_thr = pct(&hud, 0.85).max(5.0);
    let flash_thr = pct(&flash, 0.95).max(25.0);
    let spike: Vec<bool> = (0..n).map(|i| hud[i] >= hud_thr).collect();
    let mut prio = vec![0f32; n];
    for i in 0..n {
        let sp = if spike[i] { 4.0 } else { 0.0 };
        let fl = if flash[i] >= flash_thr { 1.0 } else { 0.0 };
        prio[i] = sp + rank(motion[i]) as f32 * 0.15 + fl;
    }
    let spikes = spike.iter().filter(|s| **s).count();
    live(true, |l| {
        for i in 0..n {
            if spike[i] {
                l.marks.push((off[scans[i].file] + scans[i].t, MK_HUD));
            }
        }
        l.detail = format!("Изменений в ленте убийств и надписях: {spikes}");
    });

    // насколько после каждой серии выстрелов поменялась лента/надписи (≥1 — сильнее обычного: похоже на убийство)
    let burst_ev: Vec<f32> = bursts
        .iter()
        .map(|b| {
            (0..n)
                .filter(|&i| scans[i].file == b.0 && scans[i].t >= b.1 && scans[i].t <= b.2 + 1.8)
                .map(|i| hud[i] / hud_thr)
                .fold(0.0, f32::max)
        })
        .collect();

    // 4. какие кадры показать ИИ: сначала — сразу после каждой серии выстрелов (там видно, убил ли),
    //    остальное — половина равномерно по всей записи, половина — самые «событийные»
    let budget = n.min(96);
    // (запись, секунда, после какой серии выстрелов)
    let mut targets: Vec<(usize, f64, Option<usize>)> = Vec::new();
    if !bursts.is_empty() {
        let mut order: Vec<usize> = (0..bursts.len()).collect();
        order.sort_by(|a, b| burst_ev[*b].partial_cmp(&burst_ev[*a]).unwrap_or(std::cmp::Ordering::Equal));
        let mut take: Vec<usize> = order.into_iter().take(64.min(budget.saturating_sub(8).max(1))).collect();
        take.sort();
        for bi in take {
            let b = &bursts[bi];
            targets.push((b.0, (b.2 + 0.6).min(durs[b.0] - 0.05).max(0.0), Some(bi)));
        }
    }
    let rest = budget.saturating_sub(targets.len()).max(8);
    for si in pick_frames(&scans, &prio, rest) {
        let s = &scans[si];
        if !targets.iter().any(|t| t.0 == s.file && (t.1 - s.t).abs() < 1.0) {
            targets.push((s.file, s.t, None));
        }
    }
    targets.sort_by(|a, b| (a.0, a.1).partial_cmp(&(b.0, b.1)).unwrap_or(std::cmp::Ordering::Equal));
    let pick = targets;
    let vision = cfg.provider == 0 || !cfg.key.trim().is_empty();
    let mut seen: Vec<Moment> = Vec::new();
    if vision {
        let after = pick.iter().filter(|t| t.2.is_some()).count();
        note(format!(
            "Просмотрел всю запись. Изменений в ленте убийств/надписях: {spikes}. Теперь ИИ внимательно смотрит {} кадров{}…",
            pick.len(),
            if after > 0 { format!(" (из них {after} — сразу после твоих выстрелов)") } else { String::new() }
        ));
        let mut maxw = 512;
        let mut per = 8usize;
        let mut i0 = 0usize;
        let batches = pick.len().div_ceil(per);
        while i0 < pick.len() {
            let chunk: Vec<(usize, f64, Option<usize>)> = pick[i0..(i0 + per).min(pick.len())].to_vec();
            let mut imgs = Vec::new();
            let mut minis = Vec::new();
            let mut list = String::new();
            for (k, &(tf, tt, tb)) in chunk.iter().enumerate() {
                if let Ok(img) = clipedit::thumb_w(&opened[tf], (tt * TICKS as f64) as i64, 640) {
                    if let Some(j) = jpeg(&img, maxw) {
                        imgs.push(j);
                    }
                    minis.push((img.fit(160, 90), 0u8));
                } else {
                    minis.push((Img::default(), 0u8));
                }
                let why = if tb.is_some() { " (через 0,6 с после выстрела игрока — убил ли он кого-то?)" } else { "" };
                list += &format!("Кадр {}: запись {}, время {}{why}\n", k + 1, tf + 1, fmt_t(tt));
            }
            let (a, b) = (i0 + 1, i0 + chunk.len());
            let shots_here = chunk.iter().filter(|c| c.2.is_some()).count();
            live(true, |l| {
                l.stage = format!("ИИ смотрит кадры {a}–{b} из {} (пачка {} из {batches})", pick.len(), i0 / per + 1);
                l.detail = if shots_here > 0 {
                    format!("Спросил ИИ: что на этих {} кадрах? {shots_here} из них — сразу после твоих выстрелов: убил или промах?", chunk.len())
                } else {
                    format!("Спросил ИИ: что происходит на этих {} кадрах — убийство, смерть, бой, меню?", chunk.len())
                };
                l.sheet_notes = vec![String::new(); minis.len()];
                l.sheet = minis;
                l.look = chunk.iter().map(|c| off[c.0] + c.1).collect();
                l.progress = 0.35 + 0.45 * i0 as f32 / pick.len() as f32;
            });
            let user = format!("Кадры по порядку (картинки ниже в том же порядке):\n{list}");
            match ask(cfg, SEE, &user, &imgs, 1600) {
                Ok(ans) => {
                    let arr = json_part(&ans, '[', ']').and_then(|v| v.as_array().cloned()).unwrap_or_default();
                    let mut said: Vec<String> = Vec::new();
                    // 9 — посмотрел, ничего особенного
                    let mut kinds = vec![9u8; chunk.len()];
                    let mut words = vec![String::from("ничего"); chunk.len()];
                    for (k, &(tf, tt, tb)) in chunk.iter().enumerate() {
                        let item = arr
                            .iter()
                            .find(|v| v.get("i").and_then(|x| x.as_u64()) == Some(k as u64 + 1))
                            .or_else(|| arr.get(k));
                        let Some(v) = item else { continue };
                        // кадр после выстрела: момент — сам выстрел (на нём наезд, кусок до и после)
                        let mt = tb.map_or(tt, |bi| bursts[bi].2);
                        let m = Moment {
                            file: tf,
                            t: mt,
                            event: v.get("event").and_then(|x| x.as_str()).unwrap_or("other").to_lowercase(),
                            score: (v.get("score").and_then(|x| x.as_f64()).unwrap_or(3.0).round() as i32).clamp(0, 10),
                            note: v.get("note").and_then(|x| x.as_str()).unwrap_or("").chars().take(60).collect(),
                        };
                        let kd = kind_of(&m.event);
                        kinds[k] = if kd == 0 { 9 } else { kd };
                        words[k] = match m.event.as_str() {
                            "kill" => "убийство",
                            "death" => "смерть",
                            "win" => "победа",
                            "fight" | "shoot" => "бой",
                            "explosion" => "взрыв",
                            "menu" => "меню",
                            "walk" => "ходьба",
                            _ => "ничего",
                        }
                        .to_string();
                        if !m.note.is_empty() {
                            words[k] = format!("{}: {}", words[k], m.note);
                        }
                        let word = match m.event.as_str() {
                            "kill" => "убийство",
                            "death" => "смерть",
                            "win" => "победа",
                            "fight" | "shoot" => "бой",
                            "explosion" => "взрыв",
                            _ => "",
                        };
                        if !word.is_empty() && (m.event != "fight" && m.event != "shoot" || m.score >= 7) {
                            said.push(format!("{} — {word}{}", fmt_t(off[m.file] + m.t), if m.note.is_empty() { String::new() } else { format!(": {}", m.note) }));
                        }
                        seen.push(m);
                    }
                    let detail = if said.is_empty() { "Ничего особенного на этих кадрах.".to_string() } else { said.join(" · ") };
                    if !said.is_empty() {
                        note(format!("👁 {}", said.iter().take(4).cloned().collect::<Vec<_>>().join(" · ")));
                    }
                    live(true, |l| {
                        for (k, sh) in l.sheet.iter_mut().enumerate() {
                            sh.1 = kinds.get(k).copied().unwrap_or(9);
                        }
                        l.sheet_notes = words.clone();
                        for m in seen.iter().rev().take(chunk.len()) {
                            let kd = kind_of(&m.event);
                            if kd != 0 {
                                l.marks.push((off[m.file] + m.t, kd));
                            }
                            if matches!(m.event.as_str(), "kill" | "win" | "death") {
                                let w = if m.event == "kill" { "убийство" } else if m.event == "win" { "победа" } else { "смерть" };
                                l.found.push((off[m.file] + m.t, kd, if m.note.is_empty() { w.to_string() } else { format!("{w}: {}", m.note) }));
                            }
                        }
                        l.detail = detail;
                    });
                    i0 += chunk.len();
                }
                Err(e) if (e.contains("413") || e.contains("too long") || e.contains("too large")) && maxw > 256 => {
                    // слишком большой запрос — кадры поменьше и по 4
                    maxw = 256;
                    per = 4;
                }
                Err(e) => {
                    if seen.is_empty() && i0 == 0 {
                        note(format!("ИИ не смог посмотреть кадры ({e}) — ищу лучшие моменты сам, по движению и ленте убийств."));
                        break;
                    }
                    note(format!("Часть кадров ИИ не посмотрел ({e}) — для них оцениваю сам."));
                    i0 += chunk.len();
                }
            }
        }
    } else {
        note(
            "Ключ для выбранного провайдера не вставлен, поэтому лучшие моменты ищу сам — по движению и ленте убийств. \
             Выбери «Без ключа» во вкладке «ИИ-помощник» → «⚙ Ключ и модель» — тогда кадры посмотрит бесплатная ИИ.",
        );
    }

    // 5. моменты: что увидел ИИ + изменения ленты, которые ИИ не смотрел + самые динамичные места
    let mut moments: Vec<Moment> = seen
        .iter()
        .filter(|m| matches!(m.event.as_str(), "kill" | "death" | "win") || m.score >= 6)
        .cloned()
        .collect();
    for i in 0..n {
        let s = &scans[i];
        let near = |m: &Moment| m.file == s.file && (m.t - s.t).abs() < 1.2;
        if spike[i] && !seen.iter().any(|m| near(m)) {
            // ИИ кадры смотрел, а убийства тут не нашёл — скорее всего, в ленте чужое убийство: не главный момент
            let near_shot = bursts.iter().any(|b| b.0 == s.file && s.t >= b.1 - 0.3 && s.t <= b.2 + 2.0);
            let (score, what) = if !bursts.is_empty() && !near_shot {
                (3, "изменилась лента, но ты не стрелял — скорее чужое убийство")
            } else if seen.is_empty() {
                (6, "изменилась лента/надпись")
            } else {
                (4, "изменилась лента (может быть чужое убийство)")
            };
            moments.push(Moment { file: s.file, t: s.t, event: "hud".into(), score, note: what.into() });
        }
    }
    // выстрелы: после серии поменялась лента/надпись — почти наверняка твоё убийство; нет — промах (слабый момент)
    for (bi, b) in bursts.iter().enumerate() {
        let near = |m: &Moment| m.file == b.0 && m.t >= b.1 - 0.5 && m.t <= b.2 + 2.0;
        if moments.iter().any(|m| near(m) && matches!(m.event.as_str(), "kill" | "death" | "win")) {
            continue;
        }
        moments.retain(|m| !(near(m) && m.event == "hud"));
        let looked = seen.iter().any(|m| near(m));
        let many = if b.3 > 1 { format!(" ×{}", b.3) } else { String::new() };
        if burst_ev[bi] >= 1.0 {
            let (event, score) = if looked { ("hud", 6) } else { ("kill", 7) };
            moments.push(Moment { file: b.0, t: b.2, event: event.into(), score, note: format!("выстрел{many} → появилась надпись/лента") });
        } else {
            moments.push(Moment { file: b.0, t: b.2, event: "shot".into(), score: 2 + b.3.min(4) as i32 / 2, note: format!("выстрел{many}") });
        }
    }
    // пики движения (локальные максимумы), если моментов мало
    if moments.len() < 6 {
        let mut peaks: Vec<usize> = (1..n.saturating_sub(1))
            .filter(|&i| motion[i] >= motion[i - 1] && motion[i] >= motion[i + 1] && rank(motion[i]) >= 7)
            .collect();
        peaks.sort_by(|a, b| motion[*b].partial_cmp(&motion[*a]).unwrap_or(std::cmp::Ordering::Equal));
        for i in peaks.into_iter().take(8) {
            let s = &scans[i];
            if !moments.iter().any(|m| m.file == s.file && (m.t - s.t).abs() < 2.0) {
                moments.push(Moment { file: s.file, t: s.t, event: "fight".into(), score: rank(motion[i]), note: "много движения".into() });
            }
        }
    }
    if moments.is_empty() {
        // ничего яркого не нашлось — берём равномерно, чтобы ролик всё равно получился
        for (fi, d) in durs.iter().enumerate() {
            for q in [0.25, 0.5, 0.75] {
                moments.push(Moment { file: fi, t: d * q, event: "other".into(), score: 3, note: String::new() });
            }
        }
    }
    moments.sort_by(|a, b| (a.file, a.t).partial_cmp(&(b.file, b.t)).unwrap_or(std::cmp::Ordering::Equal));
    // одно убийство видно на нескольких соседних кадрах (лента держится ~1 с) — считаем его один раз
    let mut merged: Vec<Moment> = Vec::new();
    let mut first: Vec<f64> = Vec::new();
    for m in moments {
        let dup = merged.iter().zip(first.iter()).rposition(|(p, f0)| p.file == m.file && p.event == m.event && m.t - f0 < 0.9);
        match dup {
            Some(k) => {
                if m.score > merged[k].score || merged[k].note.len() < m.note.len() {
                    merged[k].score = merged[k].score.max(m.score);
                    merged[k].note = m.note.clone();
                }
            }
            None => {
                first.push(m.t);
                merged.push(m);
            }
        }
    }
    let mut moments = merged;
    // чего хочет пользователь: смерти — только если сам просит; подписи и концовку — только если просит текст
    let low = idea.to_lowercase();
    let has = |ws: &[&str]| ws.iter().any(|w| low.contains(w));
    let want_deaths = has(&["смерт", "умира", "умер", "умру", "убивают меня", "меня убива", "death", "die", "dying", "фейл", "fail", "провал"]);
    let want_text = has(&["подпис", "текст", "надпис", "титр", "caption", "text", "subtit"]);
    let want_outro = want_text || has(&["в конце", "концовк", "outro", "финал"]);
    let want_title = want_text || has(&["заставк", "назван", "заголов", "title", "intro", "интро"]);
    // простая просьба («просто красивые переходы») — не повод вставлять моменты/эффекты от себя
    let want_action = idea.trim().is_empty()
        || has(&["момент", "убийств", "килл", "kill", "slay", "frag", "хедшот", "headshot", "импакт", "impact", "сочны", "панч", "punch", "взрыв", "лучш", "ярк", "эпич", "epic", "хайлай", "highlight", "клип", "нарез", "дайджест", "добив", "ролик"]);
    let want_effects = has(&["наезд", "зум", "zoom", "эффект", "замедл", "слоу", "slow", "повтор", "replay", "слоумо"]);
    if !want_deaths {
        // изменение ленты рядом со смертью — это строчка «тебя убили», а не твоё убийство
        let dt: Vec<(usize, f64)> = moments.iter().filter(|m| m.event == "death").map(|m| (m.file, m.t)).collect();
        moments.retain(|m| !(m.event == "hud" && dt.iter().any(|(f, t)| *f == m.file && (m.t - t).abs() < 2.0)));
    }
    let kills = moments.iter().filter(|m| m.event == "kill").count();
    let deaths = moments.iter().filter(|m| m.event == "death").count();
    let misses = moments.iter().filter(|m| m.event == "shot").count();
    note(format!(
        "Нашёл: убийств — {kills}, смертей — {deaths}{}, других ярких моментов — {}. Придумываю монтаж по твоей идее…",
        if misses > 0 { format!(", выстрелов без убийства — {misses}") } else { String::new() },
        moments.len() - kills - deaths - misses
    ));
    live(true, |l| {
        l.found = moments
            .iter()
            .filter(|m| m.event == "kill" || m.event == "win" || (m.event == "hud" && m.score >= 6) || (want_deaths && m.event == "death"))
            .map(|m| {
                let w = match m.event.as_str() {
                    "kill" => "убийство",
                    "win" => "победа",
                    "death" => "смерть",
                    _ => "похоже на убийство",
                };
                (off[m.file] + m.t, if m.event == "hud" { MK_HUD } else { kind_of(&m.event) }, if m.note.is_empty() { w.to_string() } else { format!("{w}: {}", m.note) })
            })
            .collect();
        l.look.clear();
        l.sheet.clear();
        l.stage = "ИИ придумывает монтаж по твоей идее…".into();
        l.detail = format!("убийств {kills} · смертей {deaths} · моментов всего {}", moments.len());
        l.progress = 0.82;
    });

    // 6. план монтажа
    let mut desc = String::new();
    for (i, p) in files.iter().enumerate() {
        desc += &format!(
            "{}) {} — длительность {:.1} с\n",
            i + 1,
            p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
            durs[i]
        );
    }
    let mut ml = String::new();
    for m in moments.iter().take(160) {
        ml += &format!("{}, {:.1}, {}, {}, {}\n", m.file + 1, m.t, m.event, m.score, m.note);
    }
    // активность: цифра 0–9 на каждый шаг (секунда, у длинных записей — больше)
    let mut act = String::new();
    for (fi, d) in durs.iter().enumerate() {
        let step = (d / 300.0).ceil().max(1.0);
        let mut line = String::new();
        let mut t = 0.0;
        while t < *d {
            let mx = (0..n)
                .filter(|&i| scans[i].file == fi && scans[i].t >= t && scans[i].t < t + step)
                .map(|i| rank(motion[i]) + if spike[i] { 3 } else { 0 })
                .max()
                .unwrap_or(0)
                .clamp(0, 9);
            line.push(char::from(b'0' + mx as u8));
            t += step;
        }
        act += &format!("запись {} (шаг {step:.0} с): {line}\n", fi + 1);
    }
    let mut shots_txt = String::new();
    for (fi, _) in durs.iter().enumerate() {
        let v: Vec<String> = bursts.iter().filter(|b| b.0 == fi).take(150).map(|b| format!("{:.1}", b.2)).collect();
        if !v.is_empty() {
            shots_txt += &format!("запись {}: {}\n", fi + 1, v.join(", "));
        }
    }
    let _ = std::fs::create_dir_all(music::user_dir());
    let tracks = music::user_tracks();
    let tracks_txt = if tracks.is_empty() {
        "\nСвои треки: нет.".to_string()
    } else {
        let names: Vec<String> = tracks.iter().take(40).filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned())).collect();
        format!("\nСвои треки (папка «Музыка»): {}", names.join("; "))
    };
    let idea_txt = if idea.trim().is_empty() { "Сделай клёвый динамичный монтаж лучших моментов." } else { idea.trim() };
    let user = format!(
        "Идея пользователя: {idea_txt}\n\nЗаписи:\n{desc}\nМоменты (запись, секунда, событие, оценка 0-10, что видно; \
         hud — изменилась лента убийств или надпись, скорее всего убийство; shot — выстрел игрока без замеченного \
         убийства, промах — бери, только если убийств мало):\n{ml}\nАктивность:\n{act}{}{tracks_txt}",
        if shots_txt.is_empty() { String::new() } else { format!("\nВыстрелы игрока (секунды, по мышке во время записи):\n{shots_txt}") }
    );
    let mut plan = match ask(cfg, PLAN, &user, &[], 2500).ok().and_then(|t| parse_plan(&t, &durs)) {
        Some(p) => p,
        None => {
            note("ИИ не прислал понятный план — собираю сам по лучшим моментам.");
            auto_plan(&moments, &durs)
        }
    };
    let added = complete_plan(&mut plan, &moments, &durs, want_action, want_effects, &scans, &motion);
    if added > 0 {
        note(format!("ИИ пропустил {added} ярких момент(а) — добавил их сам."));
    }
    if !want_deaths {
        let gone = drop_deaths(&mut plan, &moments);
        if plan.segs.is_empty() {
            plan = auto_plan(&moments, &durs);
            complete_plan(&mut plan, &moments, &durs, want_action, want_effects, &scans, &motion);
            drop_deaths(&mut plan, &moments);
        }
        if gone > 0 {
            note(format!("Убрал куски, где убивают тебя ({gone}) — в ролике только твои моменты."));
        }
    }
    // подписи и концовка — только по просьбе; никаких «подпишись на канал»
    let spam = |t: &str| {
        let l = t.to_lowercase();
        ["подпиш", "subscribe", "лайк", "like", "канал", "channel"].iter().any(|w| l.contains(w))
    };
    if !want_title || spam(&plan.title) {
        plan.title.clear();
    }
    if !want_title || spam(&plan.subtitle) {
        plan.subtitle.clear();
    }
    if !want_outro || spam(&plan.outro) {
        plan.outro.clear();
    }
    for s in plan.segs.iter_mut() {
        if !want_text || spam(&s.caption) {
            s.caption.clear();
        }
    }
    if plan.segs.is_empty() {
        return Err("не нашлось кусков для ролика".into());
    }
    let len: f64 = plan.segs.iter().map(|s| s.b - s.a).sum();
    let mut steps = String::new();
    for (i, s) in plan.segs.iter().enumerate().take(14) {
        steps += &format!(
            "\n{}. запись {}, {}–{}{}{}",
            i + 1,
            s.file + 1,
            fmt_t(s.a),
            fmt_t(s.b),
            match s.effect.as_str() {
                "zoom" if s.hits.len() > 1 => format!(" · наездов: {}", s.hits.len()),
                "zoom" => " · наезд".to_string(),
                "replay" if s.hits.len() > 1 => format!(" · наездов: {} + повтор", s.hits.len()),
                "replay" => " · повтор".to_string(),
                _ => String::new(),
            },
            if s.caption.is_empty() { String::new() } else { format!(" · «{}»", s.caption) }
        );
    }
    note(format!(
        "План: {}{} кусков, ~{:.0} с.{steps}\nСобираю видео (видеокарта пересжимает — обычно быстрее, чем длится ролик)…",
        if plan.title.is_empty() { String::new() } else { format!("заставка «{}», ", plan.title) },
        plan.segs.len(),
        len
    ));
    live(true, |l| {
        l.plan = plan.segs.iter().map(|s| (off[s.file] + s.a, off[s.file] + s.b)).collect();
        l.found = plan
            .segs
            .iter()
            .map(|s| {
                let k = moments.iter().filter(|m| m.file == s.file && m.t >= s.a && m.t <= s.b && m.event == "kill").count();
                let what = if k > 1 { format!("{k} убийства") } else if k == 1 { "убийство".to_string() } else { "момент".to_string() };
                (off[s.file] + s.a, if k > 0 { MK_KILL } else { MK_FIGHT }, format!("{}–{} {what}", fmt_t(off[s.file] + s.a), fmt_t(off[s.file] + s.b)))
            })
            .collect();
        l.stage = format!("Собираю видео: {} кусков, ~{len:.0} с", plan.segs.len());
        l.detail = "Заставка, переходы, наезды, подписи — видеокарта пересжимает…".into();
        l.progress = 0.9;
    });

    // 7. сборка: музыка, FFmpeg (красиво) или встроенный движок Windows (запасной); фон заставки — лучший кадр
    let best = moments
        .iter()
        .filter(|m| plan.segs.iter().any(|s| s.file == m.file && m.t >= s.a && m.t <= s.b))
        .max_by_key(|m| (m.event == "kill") as i32 * 20 + m.score)
        .or_else(|| moments.first());
    let bg = best.and_then(|m| clipedit::thumb_w(&opened[m.file], (m.t * TICKS as f64) as i64, 640).ok());
    let mus = pick_music(&plan.music, idea, &tracks);
    let (vw, vh) = (opened[0].w as i32 & !1, opened[0].h as i32 & !1);
    let ff = ff_job.and_then(|h| {
        while !h.is_finished() {
            let (g, t) = (ffmpeg::DL_GOT.load(Relaxed), ffmpeg::DL_TOTAL.load(Relaxed));
            live(false, |l| {
                l.detail = if t > 0 {
                    format!("Скачиваю движок красивого монтажа FFmpeg: {:.0} из {:.0} МБ (только в первый раз)…", g as f64 / 1048576.0, t as f64 / 1048576.0)
                } else {
                    "Проверяю движок красивого монтажа FFmpeg…".into()
                };
            });
            std::thread::sleep(Duration::from_millis(300));
        }
        h.join().ok()
    });
    match ff {
        Some(Ok(ffp)) => {
            note(format!("🎵 Музыка: {}. Собираю: замедление и наезд на убийствах, переходы в такт, цвет поярче…", mus.label()));
            match build_ff(&ffp, files, &durs, &plan, &mus, vw, vh, bg.as_ref()) {
                Ok(p) => return Ok(p),
                Err(e) => note(format!("Красивая сборка не получилась ({e}) — собираю встроенным движком Windows.")),
            }
        }
        Some(Err(e)) => note(format!("Движок FFmpeg недоступен ({e}) — собираю встроенным движком Windows (без замедлений и плавных переходов).")),
        None => {}
    }
    // музыка для запасной сборки
    let wav = std::env::temp_dir().join("AutoClicker-music.wav");
    let est: f64 = plan.segs.iter().map(|s| s.b - s.a + 0.4).sum::<f64>() + 6.0;
    let mpath: Option<PathBuf> = match &mus {
        Music::Off => None,
        Music::Synth(st) => music::render(st, est, &wav).ok().map(|_| wav.clone()),
        Music::File(p) => Some(p.clone()),
    };
    let r = match build(&opened, files, &plan, bg.as_ref(), true, mpath.as_deref()) {
        Ok(p) => Ok(p),
        // наезды/повторы не поддержались этой Windows — собираем без них
        Err(e) if plan.segs.iter().any(|s| s.effect != "none") => {
            note(format!("Наезды камеры не получились ({e}) — собираю без них."));
            build(&opened, files, &plan, bg.as_ref(), false, mpath.as_deref())
        }
        Err(e) => Err(e),
    };
    let _ = std::fs::remove_file(&wav);
    r
}

/// Какие кадры показать ИИ: половина бюджета — равномерно, остальное — по «событийности».
fn pick_frames(scans: &[Scan], prio: &[f32], budget: usize) -> Vec<usize> {
    let n = scans.len();
    if n <= budget {
        return (0..n).collect();
    }
    let mut chosen = vec![false; n];
    let even = (budget / 2).max(1);
    for k in 0..even {
        let i = (((k as f64 + 0.5) * n as f64 / even as f64) as usize).min(n - 1);
        chosen[i] = true;
    }
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|a, b| prio[*b].partial_cmp(&prio[*a]).unwrap_or(std::cmp::Ordering::Equal));
    let mut cnt = chosen.iter().filter(|c| **c).count();
    for strict in [true, false] {
        for &i in &order {
            if cnt >= budget {
                break;
            }
            if chosen[i] {
                continue;
            }
            // соседние кадры почти одинаковые — сначала берём через один
            if strict && ((i > 0 && chosen[i - 1]) || (i + 1 < n && chosen[i + 1])) {
                continue;
            }
            chosen[i] = true;
            cnt += 1;
        }
    }
    (0..n).filter(|&i| chosen[i]).collect()
}

fn parse_plan(t: &str, durs: &[f64]) -> Option<Plan> {
    let v = json_part(t, '{', '}')?;
    let s = |k: &str, n: usize| -> String { v.get(k).and_then(|x| x.as_str()).unwrap_or("").trim().chars().take(n).collect() };
    let mut segs = Vec::new();
    for it in v.get("segments")?.as_array()? {
        let f = it.get("file").and_then(|x| x.as_f64()).unwrap_or(1.0) as i64 - 1;
        if f < 0 || f as usize >= durs.len() {
            continue;
        }
        let d = durs[f as usize];
        let a = it.get("start").and_then(|x| x.as_f64()).unwrap_or(0.0).clamp(0.0, d);
        let b = it.get("end").and_then(|x| x.as_f64()).unwrap_or(0.0).clamp(0.0, d);
        if b - a < 0.5 {
            continue;
        }
        let b = b.min(a + 20.0);
        let focus = it.get("focus").and_then(|x| x.as_f64()).filter(|x| *x > a && *x < b);
        let effect = it.get("effect").and_then(|x| x.as_str()).unwrap_or("none").to_lowercase();
        segs.push(Seg {
            file: f as usize,
            a,
            b,
            caption: it.get("caption").and_then(|x| x.as_str()).unwrap_or("").trim().chars().take(40).collect(),
            tr: it.get("transition").and_then(|x| x.as_str()).unwrap_or("cut").to_lowercase(),
            focus,
            effect: if matches!(effect.as_str(), "zoom" | "replay") { effect } else { "none".into() },
            hits: Vec::new(),
        });
        if segs.len() >= 40 {
            break;
        }
    }
    if segs.is_empty() {
        return None;
    }
    Some(Plan { title: s("title", 32), subtitle: s("subtitle", 48), segs, outro: s("outro", 40), music: s("music", 120) })
}

/// Запасной план без ИИ: куски вокруг лучших моментов.
fn auto_plan(moments: &[Moment], durs: &[f64]) -> Plan {
    // есть убийства — только они; нет — лучшие из остального (не больше 12)
    let strong = |m: &Moment| matches!(m.event.as_str(), "kill" | "win") || (m.event == "hud" && m.score >= 6);
    let mut best: Vec<&Moment> = moments.iter().filter(|m| strong(m)).collect();
    if best.is_empty() {
        let mut rest: Vec<&Moment> = moments.iter().filter(|m| m.event != "death").collect();
        rest.sort_by_key(|m| -m.score);
        rest.truncate(12);
        rest.sort_by(|a, b| (a.file, a.t).partial_cmp(&(b.file, b.t)).unwrap_or(std::cmp::Ordering::Equal));
        best = rest;
    }
    if best.is_empty() {
        best = moments.iter().collect();
    }
    let mut segs: Vec<Seg> = Vec::new();
    for m in best {
        let (a, b) = ((m.t - 2.5).max(0.0), (m.t + 1.5).min(durs[m.file]));
        let caption = String::new();
        let strong = matches!(m.event.as_str(), "kill" | "hud");
        segs.push(Seg {
            file: m.file,
            a,
            b,
            caption,
            tr: if strong { "flash".into() } else { "cut".into() },
            focus: Some(m.t),
            effect: if strong { "zoom".into() } else { "none".into() },
            hits: Vec::new(),
        });
    }
    let mut p = Plan { title: String::new(), subtitle: String::new(), segs, outro: String::new(), music: String::new() };
    merge(&mut p.segs);
    p
}

/// Убрать из плана смерти игрока: кусок с убийствами до смерти обрезается перед ней, с убийствами после —
/// начинается после неё; кусок только со смертью выбрасывается. Возвращает, сколько кусков изменено/убрано.
fn drop_deaths(plan: &mut Plan, moments: &[Moment]) -> usize {
    let is_kill = |m: &Moment| m.event == "kill" || m.event == "win" || (m.event == "hud" && m.score >= 6);
    let mut changed = 0;
    plan.segs.retain_mut(|s| {
        let d = moments
            .iter()
            .filter(|m| m.file == s.file && m.event == "death" && m.t >= s.a - 0.2 && m.t <= s.b + 0.5)
            .map(|m| m.t)
            .fold(f64::INFINITY, f64::min);
        if !d.is_finite() {
            return true;
        }
        changed += 1;
        let before = moments.iter().any(|m| m.file == s.file && is_kill(m) && m.t >= s.a && m.t < d - 0.3);
        let after = moments
            .iter()
            .filter(|m| m.file == s.file && is_kill(m) && m.t > d + 0.3 && m.t <= s.b)
            .map(|m| m.t)
            .fold(f64::INFINITY, f64::min);
        if before && d - 0.5 - s.a >= 1.2 {
            s.b = s.b.min(d - 0.5);
        } else if after.is_finite() && s.b - (after - 2.5).max(d + 0.8) >= 1.2 {
            s.a = s.a.max((after - 2.5).max(d + 0.8));
        } else {
            return false;
        }
        let (a, b) = (s.a, s.b);
        s.hits.retain(|h| *h > a && *h < b - 0.2);
        if s.focus.is_some_and(|f| f <= a || f >= b) {
            s.focus = s.hits.first().copied();
        }
        if s.effect == "replay" && s.focus.is_none() {
            s.effect = "zoom".into();
        }
        if s.effect != "none" && s.hits.is_empty() && s.focus.is_none() {
            s.effect = "none".into();
        }
        true
    });
    changed
}

/// Склеить пересекающиеся куски одной записи (план по времени).
fn merge(segs: &mut Vec<Seg>) {
    let mut out: Vec<Seg> = Vec::new();
    for s in segs.drain(..) {
        if let Some(l) = out.last_mut() {
            if l.file == s.file && s.a <= l.b + 0.3 && s.a >= l.a - 0.01 {
                l.b = l.b.max(s.b);
                if l.caption.is_empty() {
                    l.caption = s.caption;
                }
                if l.focus.is_none() {
                    l.focus = s.focus;
                }
                if l.effect == "none" {
                    l.effect = s.effect;
                }
                continue;
            }
        }
        out.push(s);
    }
    *segs = out;
}

/// Куски не должны показывать одно и то же дважды: пересечение с уже взятым куском той же записи обрезается
/// (остаётся бо́льшая часть), а кусок короче 0,8 с выбрасывается. Повтор (replay) делает сборка — отдельно.
fn no_overlap(segs: &mut Vec<Seg>, moments: &[Moment]) {
    let mut out: Vec<Seg> = Vec::new();
    for mut s in segs.drain(..) {
        for p in out.iter().filter(|p| p.file == s.file) {
            if s.b <= p.a || s.a >= p.b {
                continue;
            }
            if s.a >= p.a && s.b <= p.b {
                s.b = s.a; // целиком внутри уже взятого
                break;
            }
            let left = (p.a - s.a).max(0.0);
            let right = (s.b - p.b).max(0.0);
            if right >= left {
                s.a = p.b;
            } else {
                s.b = p.a;
            }
        }
        if s.b - s.a < 0.8 {
            continue;
        }
        if s.focus.is_some_and(|f| f < s.a || f > s.b) {
            s.focus = moments
                .iter()
                .filter(|m| m.file == s.file && m.t > s.a && m.t < s.b)
                .max_by_key(|m| (m.event == "kill") as i32 * 20 + m.score)
                .map(|m| m.t);
        }
        out.push(s);
    }
    *segs = out;
}

/// Разворачиваем начало куска назад до начала боя: от `s.a` идём против времени, пока кадр «дышит» (движение
/// выше тихой линии — 20-й перцентиль всего движения), и останавливаемся на двух «тихих» кадрах подряд или через 7 с.
/// Так в ролик попадает ВЕСЬ бой — от первой стычки, а не только момент убийства.
fn extend_to_fight_start(s: &mut Seg, scans: &[Scan], motion: &[f32]) {
    if s.b - s.a >= 12.0 {
        return; // и так длинный кусок — не растягиваем дальше
    }
    let mut calm: Vec<f32> = motion.to_vec();
    if calm.is_empty() {
        return;
    }
    calm.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let calm = calm[calm.len() / 5] * 1.15;
    let mut start = match (0..scans.len()).filter(|&i| scans[i].file == s.file && scans[i].t < s.a).max() {
        Some(i) => i + 1,
        None => return,
    };
    let back_limit = (s.a - 7.0).max(0.0);
    let mut below = 0;
    while start > 0 {
        let i = start - 1;
        if scans[i].file != s.file || scans[i].t < back_limit {
            break;
        }
        if motion[i] <= calm {
            below += 1;
            if below >= 2 {
                break;
            }
        } else {
            below = 0;
        }
        start = i;
    }
    let a = (scans[start].t - 0.4).max(0.0);
    if a < s.a - 0.9 {
        s.a = a;
    }
}

/// Дополнить план: если ИИ пропустил больше половины убийств — добавить их (ТОЛЬКО когда идея про моменты);
/// у каждого куска — главный момент. Возвращает, сколько кусков добавлено.
fn complete_plan(plan: &mut Plan, moments: &[Moment], durs: &[f64], want_action: bool, want_effects: bool, scans: &[Scan], motion: &[f32]) -> usize {
    if want_action {
        for s in plan.segs.iter_mut() {
            extend_to_fight_start(s, scans, motion);
        }
    }
    fn covered(p: &Plan, m: &Moment) -> bool {
        p.segs.iter().any(|s| s.file == m.file && m.t >= s.a - 0.3 && m.t <= s.b + 0.3)
    }
    let strong: Vec<&Moment> = moments.iter().filter(|m| m.event == "kill" || (m.event == "win") || (m.event == "hud" && m.score >= 6)).collect();
    let missing: Vec<&Moment> = strong.iter().copied().filter(|m| !covered(&*plan, m)).collect();
    let mut added = 0;
    let len: f64 = plan.segs.iter().map(|s| s.b - s.a).sum();
    if want_action && !missing.is_empty() && (missing.len() * 2 > strong.len() || plan.segs.len() <= 2) && len < 90.0 {
        let chrono = plan.segs.windows(2).all(|w| (w[0].file, w[0].a) <= (w[1].file, w[1].a));
        for m in missing.iter().take(20) {
            let mut seg = Seg {
                file: m.file,
                a: (m.t - 2.5).max(0.0),
                b: (m.t + 1.3).min(durs[m.file]),
                caption: String::new(),
                tr: "flash".into(),
                focus: Some(m.t),
                effect: "zoom".into(),
                hits: Vec::new(),
            };
            extend_to_fight_start(&mut seg, scans, motion);
            plan.segs.push(seg);
            added += 1;
        }
        if chrono {
            plan.segs.sort_by(|a, b| (a.file, a.a).partial_cmp(&(b.file, b.a)).unwrap_or(std::cmp::Ordering::Equal));
            merge(&mut plan.segs);
        }
    }
    for s in plan.segs.iter_mut() {
        if s.focus.is_none() {
            s.focus = moments
                .iter()
                .filter(|m| m.file == s.file && m.t > s.a && m.t < s.b)
                .max_by_key(|m| (m.event == "kill") as i32 * 20 + m.score)
                .map(|m| m.t);
        }
    }
    no_overlap(&mut plan.segs, moments);
    // если идея не про эффекты — никаких зумов/повторов: оставляем только то, что попросили
    if !want_effects {
        for s in plan.segs.iter_mut() {
            s.effect = "none".into();
            s.hits.clear();
        }
    }
    // наезд на КАЖДОЕ убийство в куске (не чаще раза в 1,5 с), а не только на главный момент
    if want_effects {
    for s in plan.segs.iter_mut() {
        if s.effect == "none" {
            continue;
        }
        let mut hits: Vec<f64> = Vec::new();
        for m in moments.iter().filter(|m| {
            m.file == s.file && m.t > s.a + 0.3 && m.t < s.b - 0.25 && (m.event == "kill" || (m.event == "hud" && m.score >= 6))
        }) {
            if hits.last().is_none_or(|h| m.t - h >= 1.5) && hits.len() < 8 {
                hits.push(m.t);
            }
        }
        if hits.is_empty() {
            hits.extend(s.focus);
        }
        s.hits = hits;
    }
    }
    // длинный кусок с несколькими убийствами режем на короткие (между убийствами, со вспышкой) —
    // так ролик динамичнее, а не «две минуты подряд»; при простой идее куски не режем
    let mut out: Vec<Seg> = Vec::new();
    for s in plan.segs.drain(..) {
        if !want_effects || s.b - s.a <= 9.0 || s.hits.len() < 2 {
            out.push(s);
            continue;
        }
        let mut cuts: Vec<f64> = Vec::new();
        let mut from = s.a;
        for w in s.hits.windows(2) {
            let mid = (w[0] + w[1]) / 2.0;
            if mid - from >= 2.5 && s.b - mid >= 2.5 {
                cuts.push(mid);
                from = mid;
            }
        }
        let mut a = s.a;
        for (k, &c) in cuts.iter().chain(std::iter::once(&s.b)).enumerate() {
            let hits: Vec<f64> = s.hits.iter().copied().filter(|h| *h > a && *h < c).collect();
            out.push(Seg {
                file: s.file,
                a,
                b: c,
                caption: if k == 0 { s.caption.clone() } else { String::new() },
                tr: if k == 0 { s.tr.clone() } else { "flash".into() },
                focus: hits.first().copied().or(if k == 0 { s.focus } else { None }),
                effect: if s.effect == "replay" && s.focus.is_some_and(|f| f > a && f < c) { "replay".into() } else { "zoom".into() },
                hits,
            });
            a = c;
        }
    }
    plan.segs = out;
    // повторов — не больше двух
    let mut rp = 0;
    for s in plan.segs.iter_mut() {
        if s.effect == "replay" {
            rp += 1;
            if rp > 2 || s.focus.is_none() {
                s.effect = "zoom".into();
            }
        }
    }
    added
}

// ---------- картинки для заставок и подписей ----------

/// Нарисовать GDI-картинку w×h, вернуть пиксели DIB (0xAARRGGBB, альфа от GDI не трогается).
unsafe fn gdi(w: i32, h: i32, draw: impl FnOnce(HDC)) -> Option<Vec<u32>> {
    gdi_on(w, h, None, draw)
}

/// То же, но поверх готовой картинки `init` (пиксели 0x00RRGGBB, w×h).
unsafe fn gdi_on(w: i32, h: i32, init: Option<&[u32]>, draw: impl FnOnce(HDC)) -> Option<Vec<u32>> {
    let screen = GetDC(null_mut());
    let mem = CreateCompatibleDC(screen);
    let mut bi: BITMAPINFO = std::mem::zeroed();
    bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    bi.bmiHeader.biWidth = w;
    bi.bmiHeader.biHeight = -h;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    bi.bmiHeader.biCompression = BI_RGB;
    let mut bits: *mut core::ffi::c_void = null_mut();
    let bmp = CreateDIBSection(mem, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    let out = if !bmp.is_null() && !bits.is_null() {
        let old = SelectObject(mem, bmp);
        if let Some(src) = init {
            let dst = std::slice::from_raw_parts_mut(bits as *mut u32, (w * h) as usize);
            let k = dst.len().min(src.len());
            dst[..k].copy_from_slice(&src[..k]);
        }
        draw(mem);
        GdiFlush();
        let v = std::slice::from_raw_parts(bits as *const u32, (w * h) as usize).to_vec();
        SelectObject(mem, old);
        DeleteObject(bmp);
        Some(v)
    } else {
        None
    };
    DeleteDC(mem);
    ReleaseDC(null_mut(), screen);
    out
}

fn save_png(path: &Path, w: i32, h: i32, px: &[u32], alpha: impl Fn(i32, i32) -> u8) -> Result<(), String> {
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let p = px[(y * w + x) as usize];
            rgba.extend_from_slice(&[((p >> 16) & 0xFF) as u8, ((p >> 8) & 0xFF) as u8, (p & 0xFF) as u8, alpha(x, y)]);
        }
    }
    let f = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(f), w as u32, h as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut wr = enc.write_header().map_err(|e| e.to_string())?;
    wr.write_image_data(&rgba).map_err(|e| e.to_string())?;
    Ok(())
}

/// Размытый и затемнённый кадр на весь экран (фон заставки), пиксели 0x00RRGGBB.
fn blur_bg(img: &Img, w: i32, h: i32) -> Vec<u32> {
    let small = img.fit((w / 10).max(8), (h / 10).max(5));
    let (sw, sh) = (small.w.max(1), small.h.max(1));
    let mut out = vec![0u32; (w * h) as usize];
    if small.px.is_empty() {
        return out;
    }
    for y in 0..h {
        let fy = ((y as f32 + 0.5) * sh as f32 / h as f32 - 0.5).clamp(0.0, (sh - 1) as f32);
        let (y0, ty) = (fy as i32, fy - fy.floor());
        let y1 = (y0 + 1).min(sh - 1);
        for x in 0..w {
            let fx = ((x as f32 + 0.5) * sw as f32 / w as f32 - 0.5).clamp(0.0, (sw - 1) as f32);
            let (x0, tx) = (fx as i32, fx - fx.floor());
            let x1 = (x0 + 1).min(sw - 1);
            let px = |xx: i32, yy: i32| small.px[(yy * sw + xx) as usize];
            let (a, b, c, d) = (px(x0, y0), px(x1, y0), px(x0, y1), px(x1, y1));
            let ch = |sh_: u32| -> u32 {
                let g = |p: u32| ((p >> sh_) & 0xFF) as f32;
                let top = g(a) + (g(b) - g(a)) * tx;
                let bot = g(c) + (g(d) - g(c)) * tx;
                ((top + (bot - top) * ty) * 0.42) as u32
            };
            // Img: R — младший байт; DIB: R — старший
            out[(y * w + x) as usize] = ch(0) << 16 | ch(8) << 8 | ch(16);
        }
    }
    out
}

/// Полный кадр: фон (размытый кадр игры или тёмный), крупный заголовок, подзаголовок.
fn card_png(path: &Path, w: i32, h: i32, title: &str, sub: &str, bg: Option<&Img>) -> Result<(), String> {
    let init = bg.map(|b| blur_bg(b, w, h));
    let px = unsafe {
        gdi_on(w, h, init.as_deref(), |dc| {
            if init.is_none() {
                gfx::fill(dc, &RECT { left: 0, top: 0, right: w, bottom: h }, 0x0014_1210);
            }
            let tf = gfx::font(h / 8, 900, false, "Segoe UI");
            let sf = gfx::font(h / 26, 600, false, "Segoe UI");
            let cy = h / 2;
            let tr = RECT { left: w / 12, top: cy - h / 6, right: w - w / 12, bottom: cy + h / 30 };
            gfx::text(dc, title, &tr, tf, 0x00F4_F4F4, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            // красная черта под заголовком
            let lw = w / 9;
            gfx::fill(dc, &RECT { left: (w - lw) / 2, top: cy + h / 22, right: (w + lw) / 2, bottom: cy + h / 22 + (h / 140).max(3) }, 0x0028_2BE6);
            if !sub.is_empty() {
                let sr = RECT { left: w / 10, top: cy + h / 12, right: w - w / 10, bottom: cy + h / 5 };
                gfx::text(dc, sub, &sr, sf, 0x00B8_C0C8, DT_CENTER | DT_WORDBREAK);
            }
            DeleteObject(tf);
            DeleteObject(sf);
        })
    }
    .ok_or("не нарисовалась заставка")?;
    // виньетка с красноватым светом снизу — заставка не «плоская»
    let mut px = px;
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = ((x - w / 2) as f32 / w as f32, (y - h / 2) as f32 / h as f32);
            let v = (1.0 - (dx * dx + dy * dy) * 1.6).clamp(0.35, 1.0);
            let glow = (1.0 - ((y as f32 / h as f32) - 1.0).abs() * 2.2).clamp(0.0, 1.0) * 40.0;
            let i = (y * w + x) as usize;
            let p = px[i];
            let r = (((p >> 16) & 0xFF) as f32 * v + glow).min(255.0) as u32;
            let g = (((p >> 8) & 0xFF) as f32 * v).min(255.0) as u32;
            let b = ((p & 0xFF) as f32 * v).min(255.0) as u32;
            px[i] = r << 16 | g << 8 | b;
        }
    }
    save_png(path, w, h, &px, |_, _| 255)
}

fn solid_png(path: &Path, w: i32, h: i32, c: u32) -> Result<(), String> {
    let px = vec![c; (w * h) as usize];
    save_png(path, w, h, &px, |_, _| 255)
}

/// Подпись: тёмная скруглённая плашка с жирным белым текстом. Возвращает размер.
fn caption_png(path: &Path, vh: i32, text: &str) -> Result<(i32, i32), String> {
    let fs = (vh / 18).max(18);
    let chars = text.chars().count() as i32;
    let w = (chars * fs * 58 / 100 + fs * 2).clamp(fs * 4, fs * 26);
    let h = fs * 2;
    let px = unsafe {
        gdi(w, h, |dc| {
            gfx::fill(dc, &RECT { left: 0, top: 0, right: w, bottom: h }, 0x0018_1614);
            let f = gfx::font(fs, 800, false, "Segoe UI");
            gfx::text(dc, text, &RECT { left: fs / 2, top: 0, right: w - fs / 2, bottom: h }, f, 0x00FF_FFFF, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            gfx::fill(dc, &RECT { left: 0, top: h - (h / 14).max(3), right: w, bottom: h }, 0x0028_2BE6);
            DeleteObject(f);
        })
    }
    .ok_or("не нарисовалась подпись")?;
    let rad = (h / 3) as f32;
    save_png(path, w, h, &px, |x, y| {
        let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
        let cx = fx.clamp(rad, w as f32 - rad);
        let cy = fy.clamp(rad, h as f32 - rad);
        let d = ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt();
        ((rad - d + 0.5).clamp(0.0, 1.0) * 235.0) as u8
    })?;
    Ok((w, h))
}

fn image_clip(path: &Path, secs: f64) -> Result<MediaClip, String> {
    let werr = |e: windows::core::Error| e.message().to_string();
    let f = StorageFile::GetFileFromPathAsync(&clipedit::hs(path)).and_then(|a| a.join()).map_err(werr)?;
    MediaClip::CreateFromImageFileAsync(&f, TimeSpan { Duration: (secs * TICKS as f64) as i64 })
        .and_then(|a| a.join())
        .map_err(werr)
}

/// Кусок записи [a, b] секунд.
fn piece(o: &clipedit::Opened, a: f64, b: f64) -> Result<MediaClip, String> {
    let werr = |e: windows::core::Error| e.message().to_string();
    let c = MediaClip::CreateFromFileAsync(&o.file).and_then(|x| x.join()).map_err(werr)?;
    let (a, b) = ((a * TICKS as f64) as i64, (b * TICKS as f64) as i64);
    c.SetTrimTimeFromStart(TimeSpan { Duration: a.clamp(0, o.dur) }).map_err(werr)?;
    c.SetTrimTimeFromEnd(TimeSpan { Duration: (o.dur - b).clamp(0, o.dur) }).map_err(werr)?;
    Ok(c)
}

/// Наезд камеры: поверх куска [a, b] кладём тот же кусок, увеличенный в 1/k раз и выровненный по центру
/// (края уходят за кадр). Так не нужны видеоэффекты — они ломаются на части видеокарт.
fn zoom(layer: &MediaOverlayLayer, o: &clipedit::Opened, a: f64, b: f64, from: f64, vw: i32, vh: i32, k: f32) -> windows::core::Result<()> {
    let c = MediaClip::CreateFromFileAsync(&o.file)?.join()?;
    let (ta, tb) = ((a * TICKS as f64) as i64, (b * TICKS as f64) as i64);
    c.SetTrimTimeFromStart(TimeSpan { Duration: ta.clamp(0, o.dur) })?;
    c.SetTrimTimeFromEnd(TimeSpan { Duration: (o.dur - tb).clamp(0, o.dur) })?;
    let (w, h) = (vw as f32 / k, vh as f32 / k);
    let ov = MediaOverlay::Create(&c)?;
    ov.SetPosition(Rect { X: (vw as f32 - w) / 2.0, Y: (vh as f32 - h) / 2.0, Width: w, Height: h })?;
    ov.SetDelay(TimeSpan { Duration: (from * TICKS as f64) as i64 })?;
    let _ = ov.SetAudioEnabled(false);
    layer.Overlays()?.Append(&ov)?;
    Ok(())
}

fn build(opened: &[clipedit::Opened], files: &[PathBuf], plan: &Plan, bg: Option<&Img>, fx: bool, music: Option<&Path>) -> Result<PathBuf, String> {
    let werr = |e: windows::core::Error| e.message().to_string();
    let (vw, vh) = (opened[0].w as i32 & !1, opened[0].h as i32 & !1);
    let tmp = std::env::temp_dir().join("AutoClicker-montage");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let white = tmp.join("flash.png");
    let black = tmp.join("black.png");
    solid_png(&white, vw, vh, 0x00FF_FFFF)?;
    solid_png(&black, vw, vh, 0)?;

    let comp = MediaComposition::new().map_err(werr)?;
    let clips = comp.Clips().map_err(werr)?;
    let layer = MediaOverlayLayer::new().map_err(werr)?;
    let overlays = layer.Overlays().map_err(werr)?;
    let mut at = 0f64; // где сейчас конец ролика, с

    // подпись поверх видео: где (доля высоты), с какого момента и сколько
    let overlay = |name: &str, text: &str, y: f32, from: f64, secs: f64, big: bool| -> Result<(), String> {
        let p = tmp.join(name);
        let (cw, ch) = caption_png(&p, if big { vh * 5 / 4 } else { vh }, text)?;
        let cc = image_clip(&p, secs)?;
        let ov = MediaOverlay::Create(&cc).map_err(werr)?;
        ov.SetPosition(Rect {
            X: ((vw - cw) / 2) as f32,
            Y: (vh as f32 * y - ch as f32 / 2.0).max(0.0),
            Width: cw as f32,
            Height: ch as f32,
        })
        .map_err(werr)?;
        ov.SetDelay(TimeSpan { Duration: (from * TICKS as f64) as i64 }).map_err(werr)?;
        let _ = ov.SetAudioEnabled(false);
        overlays.Append(&ov).map_err(werr)?;
        Ok(())
    };

    if !plan.title.is_empty() {
        let p = tmp.join("title.png");
        card_png(&p, vw, vh, &plan.title, &plan.subtitle, bg)?;
        clips.Append(&image_clip(&p, 2.2)?).map_err(werr)?;
        at += 2.2;
        clips.Append(&image_clip(&black, 0.2)?).map_err(werr)?;
        at += 0.2;
    }
    for (i, s) in plan.segs.iter().enumerate() {
        match s.tr.as_str() {
            "flash" if i > 0 || plan.title.is_empty() => {
                clips.Append(&image_clip(&white, 0.08)?).map_err(werr)?;
                at += 0.08;
            }
            "fade" if i > 0 => {
                clips.Append(&image_clip(&black, 0.35)?).map_err(werr)?;
                at += 0.35;
            }
            _ => {}
        }
        let o = &opened[s.file];
        let start = at;
        // куски: обычный → наезд в момент focus → обычный
        let mut parts: Vec<(f64, f64, bool)> = Vec::new();
        let mut cur = s.a;
        if fx && s.effect != "none" {
            for &f in &s.hits {
                let z0 = f - 0.1;
                if z0 < cur + 0.2 || f + 0.2 >= s.b {
                    continue;
                }
                let mut z1 = (f + 0.75).min(s.b);
                if s.b - z1 <= 0.15 {
                    z1 = s.b;
                }
                parts.push((cur, z0, false));
                parts.push((z0, z1, true));
                cur = z1;
            }
        }
        if s.b - cur > 0.05 {
            parts.push((cur, s.b, false));
        }
        for (a, b, z) in parts {
            let c = piece(o, a, b)?;
            if z {
                zoom(&layer, o, a, b, at, vw, vh, 0.74).map_err(werr)?;
            }
            clips.Append(&c).map_err(werr)?;
            at += b - a;
        }
        let len = s.b - s.a;
        if !s.caption.is_empty() && len > 1.0 {
            overlay(&format!("cap{i}.png"), &s.caption, 0.80, start + 0.25, (len - 0.4).min(2.8), false)?;
        }
        // повтор лучшего момента: вспышка → тот же момент крупно, с плашкой «REPLAY»
        if fx && s.effect == "replay" {
            if let Some(f) = s.focus {
                let (ra, rb) = ((f - 1.4).max(s.a), (f + 0.6).min(s.b));
                if rb - ra > 0.6 {
                    clips.Append(&image_clip(&white, 0.08)?).map_err(werr)?;
                    at += 0.08;
                    let c = piece(o, ra, rb)?;
                    zoom(&layer, o, ra, rb, at, vw, vh, 0.8).map_err(werr)?;
                    clips.Append(&c).map_err(werr)?;
                    overlay(&format!("rp{i}.png"), "REPLAY", 0.12, at + 0.05, (rb - ra - 0.1).max(0.3), false)?;
                    at += rb - ra;
                }
            }
        }
    }
    if !plan.outro.is_empty() {
        clips.Append(&image_clip(&black, 0.3)?).map_err(werr)?;
        let p = tmp.join("outro.png");
        card_png(&p, vw, vh, &plan.outro, "", bg)?;
        clips.Append(&image_clip(&p, 1.8)?).map_err(werr)?;
    }
    if overlays.Size().unwrap_or(0) > 0 {
        comp.OverlayLayers().and_then(|l| l.Append(&layer)).map_err(werr)?;
    }
    // музыка фоном: тише звука игры, ровно на длину ролика
    if let Some(m) = music {
        let add = || -> windows::core::Result<()> {
            let f = StorageFile::GetFileFromPathAsync(&clipedit::hs(m))?.join()?;
            let tr = BackgroundAudioTrack::CreateFromFileAsync(&f)?.join()?;
            let len = comp.Duration()?.Duration;
            let orig = tr.OriginalDuration()?.Duration;
            if orig > len {
                tr.SetTrimTimeFromEnd(TimeSpan { Duration: orig - len })?;
            }
            tr.SetVolume(0.45)?;
            comp.BackgroundAudioTracks()?.Append(&tr)?;
            Ok(())
        };
        if let Err(e) = add() {
            note(format!("Музыку добавить не получилось ({}) — ролик без неё.", e.message()));
        }
    }
    let out = out_name(files);
    // собираем во временный файл и только готовый кладём к записям — иначе недописанный ролик
    // появится в списке «Твои записи» и не откроется
    let part = std::env::temp_dir().join("AutoClicker-montage-render.mp4");
    let _ = std::fs::remove_file(&part);
    let r = clipedit::render(&comp, part.clone(), &opened[0].file);
    let _ = std::fs::remove_dir_all(&tmp);
    match r {
        Ok(_) => {
            if std::fs::rename(&part, &out).is_err() {
                std::fs::copy(&part, &out).map_err(|e| format!("не получилось сохранить ролик: {e}"))?;
                let _ = std::fs::remove_file(&part);
            }
            Ok(out)
        }
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            Err(e)
        }
    }
}

/// Проверка в CI: `AutoClicker.exe --montage-test видео.mp4 out.txt` — весь путь без окна:
/// кадры → ИИ без ключа → план → сборка ролика.
pub fn self_test(video: &str, out: &str) {
    let t0 = std::time::Instant::now();
    let r = run(
        &ai::Cfg::default(),
        &[PathBuf::from(video)],
        "Динамичная нарезка, заголовок ТЕСТ, короткие подписи, в конце надпись GG",
    );
    let notes: Vec<String> = ai::CHAT
        .lock()
        .map(|c| c.iter().map(|m| m.text.replace('\n', " / ")).collect())
        .unwrap_or_default();
    let head = match r {
        Ok(p) => format!(
            "OK {} ({} байт, {:.0} с)",
            p.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default(),
            std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0),
            t0.elapsed().as_secs_f32()
        ),
        Err(e) => format!("ERR {e}"),
    };
    let _ = std::fs::write(out, format!("{head} :: {}", notes.join(" | ")));
}

// ---------- красивая сборка через FFmpeg ----------

/// Какая музыка пойдёт в ролик.
enum Music {
    Off,
    /// трек, который программа сама «напишет»: drive / phonk / chill
    Synth(&'static str),
    /// свой трек пользователя из папки «Музыка»
    File(PathBuf),
}

impl Music {
    fn label(&self) -> String {
        match self {
            Music::Off => "без музыки".into(),
            Music::Synth("phonk") => "фонк (свой трек программы)".into(),
            Music::Synth("chill") => "спокойный lo-fi (свой трек программы)".into(),
            Music::Synth(_) => "энергичный бит (свой трек программы)".into(),
            Music::File(p) => format!("«{}»", p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()),
        }
    }
}

/// Музыка по плану ИИ и идее пользователя.
fn pick_music(plan_music: &str, idea: &str, tracks: &[PathBuf]) -> Music {
    let low = idea.to_lowercase();
    if ["без музык", "без звука музык", "no music", "без трека"].iter().any(|w| low.contains(w)) {
        return Music::Off;
    }
    let pm = plan_music.trim().to_lowercase();
    let stem = |p: &PathBuf| p.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
    // трек назван по имени — в идее или в плане
    for t in tracks {
        let st = stem(t);
        if st.chars().count() >= 3 && (low.contains(&st) || (!pm.is_empty() && (pm.contains(&st) || st.contains(&pm)))) {
            return Music::File(t.clone());
        }
    }
    if !tracks.is_empty() && ["свою музык", "мою музык", "мой трек", "свой трек", "мои треки", "из папки"].iter().any(|w| low.contains(w)) {
        return Music::File(tracks[0].clone());
    }
    let from_idea = music::style_of(&low);
    if from_idea != "drive" {
        return if from_idea == "none" { Music::Off } else { Music::Synth(from_idea) };
    }
    match music::style_of(&pm) {
        "none" if !pm.is_empty() => Music::Off,
        "phonk" => Music::Synth("phonk"),
        "chill" => Music::Synth("chill"),
        _ => Music::Synth("drive"),
    }
}

/// Куда положить готовый ролик: «ИИ-монтаж.mp4», «ИИ-монтаж 2.mp4»…
fn out_name(files: &[PathBuf]) -> PathBuf {
    let dir = files[0].parent().map(Path::to_path_buf).unwrap_or_default();
    let mut n = 1;
    loop {
        let p = dir.join(if n == 1 { "ИИ-монтаж.mp4".to_string() } else { format!("ИИ-монтаж {n}.mp4") });
        if !p.exists() {
            break p;
        }
        n += 1;
    }
}

/// Сборка через FFmpeg: каждый кусок — свой вход; на убийствах плавный наезд и вспышка, у лучших — замедление
/// с «глубоким» звуком; между кусками — переходы (белая вспышка, сдвиг, наплыв) ровно в долю музыки;
/// цвет поярче, резкость, музыка приседает под звук игры, в начале и в конце — плавное появление/затухание.
fn build_ff(ff: &Path, files: &[PathBuf], durs: &[f64], plan: &Plan, mus: &Music, vw: i32, vh: i32, bg: Option<&Img>) -> Result<PathBuf, String> {
    struct S {
        /// картинка вместо видео (заставка / концовка)
        img: Option<PathBuf>,
        /// подпись поверх куска: картинка, ширина, высота
        cap: Option<(PathBuf, i32, i32)>,
        /// куда можно продлить кусок (конец записи)
        maxb: f64,
        file: usize,
        a: f64,
        b: f64,
        /// убийства (секунды от начала куска)
        hits: Vec<f64>,
        /// замедление: (от, до) секунды от начала куска
        slow: Option<(f64, f64)>,
        /// переход ПЕРЕД этим куском и его длина
        tr: &'static str,
        d: f64,
        /// самая поздняя точка, раньше которой нельзя закончить кусок
        min_b: f64,
    }
    const SLOW: f64 = 2.0;
    let tmp = std::env::temp_dir().join("AutoClicker-ff");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let (mut ow, mut oh) = (vw.max(64), vh.max(64));
    if ow > 1920 {
        oh = oh * 1920 / ow;
        ow = 1920;
    }
    ow &= !1;
    oh &= !1;

    // темп музыки (у своего трека — ищем по громкости) и откуда его начать, чтобы доля пришлась на 0 с
    let (bpm, mus_off) = match mus {
        Music::Off => (0.0, 0.0),
        Music::Synth(st) => (music::bpm_of(st), 0.0),
        Music::File(p) => {
            live(true, |l| l.detail = "Слушаю твой трек: ищу темп, чтобы резать куски в такт…".into());
            ffmpeg::pcm_mono(ff, p, 60.0, 11025).and_then(|pcm| music::detect_beat(&pcm, 11025)).unwrap_or((0.0, 0.0))
        }
    };
    let beat = if bpm > 0.0 { 60.0 / bpm } else { 0.0 };
    let td = if beat > 0.0 { (beat / 2.0).clamp(0.18, 0.34) } else { 0.28 };
    let fr = |x: f64| (x * 60.0).round() / 60.0;

    let n = plan.segs.len().min(30);
    let mut ss: Vec<S> = Vec::with_capacity(n + 2);
    if !plan.title.is_empty() {
        let p = tmp.join("title.png");
        card_png(&p, ow, oh, &plan.title, &plan.subtitle, bg)?;
        ss.push(S { img: Some(p), cap: None, maxb: 3.4, file: 0, a: 0.0, b: 2.2, hits: Vec::new(), slow: None, tr: "fade", d: 0.0, min_b: 1.6 });
    }
    let mut slow_left = 4;
    for (i, s) in plan.segs.iter().take(n).enumerate() {
        let hits: Vec<f64> = if s.effect == "none" { Vec::new() } else { s.hits.iter().map(|h| h - s.a).collect() };
        let want_slow = s.effect == "replay" || (i + 1 == n && !hits.is_empty()) || (!hits.is_empty() && i % 3 == 1);
        let mut slow = None;
        if want_slow && slow_left > 0 {
            if let Some(f) = s.focus.map(|f| f - s.a).or(hits.first().copied()) {
                let (x, y) = (f - 0.12, f + 0.42);
                if x > 0.3 && y < (s.b - s.a) - 0.15 {
                    slow = Some((x, y));
                    slow_left -= 1;
                }
            }
        }
        let tr = match s.tr.as_str() {
            "fade" => "fade",
            "cut" => "smoothleft",
            _ => {
                if i % 4 == 3 {
                    "zoomin"
                } else {
                    "fadewhite"
                }
            }
        };
        let last_hit = hits.iter().copied().fold(0.0, f64::max);
        let min_b = s.a + (last_hit + 0.55).max(slow.map_or(0.0, |w| w.1 + 0.3)).max(1.4);
        let cap = if s.caption.is_empty() {
            None
        } else {
            let p = tmp.join(format!("cap{i}.png"));
            caption_png(&p, oh, &s.caption).ok().map(|(w, h)| (p, w, h))
        };
        let first = ss.is_empty();
        ss.push(S {
            img: None,
            cap,
            maxb: durs[s.file] - 0.03,
            file: s.file,
            a: fr(s.a),
            b: fr(s.b),
            hits,
            slow,
            tr,
            d: if first { 0.0 } else if tr == "smoothleft" { td * 0.8 } else { td },
            min_b,
        });
    }
    if !plan.outro.is_empty() {
        let p = tmp.join("outro.png");
        card_png(&p, ow, oh, &plan.outro, "", bg)?;
        ss.push(S { img: Some(p), cap: None, maxb: 3.4, file: 0, a: 0.0, b: 1.8, hits: Vec::new(), slow: None, tr: "fade", d: td, min_b: 1.4 });
    }
    let len_of = |s: &S| (s.b - s.a) + s.slow.map_or(0.0, |w| (w.1 - w.0) * (SLOW - 1.0));
    let lens_hint = len_of;
    // переходы — ровно в долю: середина перехода k = O_k + d_k/2 подгоняется концом предыдущего куска
    if beat > 0.0 {
        for k in 1..ss.len() {
            let before: f64 = ss[..k].iter().map(len_of).sum::<f64>() - ss[1..=k].iter().map(|x| x.d).sum::<f64>();
            let mid = before + ss[k].d / 2.0;
            let target = (mid / beat).round() * beat;
            let base = target - mid;
            let (maxb, pa, pb, pd, pmin) = (ss[k - 1].maxb, ss[k - 1].a, ss[k - 1].b, ss[k - 1].d, ss[k - 1].min_b);
            let need = ss[k].d + pd + 0.6;
            for delta in [base, base + beat, base - beat, base + 2.0 * beat] {
                let nb = fr(pb + delta);
                if nb <= maxb && nb >= pmin && nb - pa >= need {
                    ss[k - 1].b = nb;
                    break;
                }
            }
        }
    }
    let lens: Vec<f64> = ss.iter().map(len_of).collect();
    let total: f64 = lens.iter().sum::<f64>() - ss.iter().map(|x| x.d).sum::<f64>();
    if total < 1.0 {
        return Err("слишком короткий ролик".into());
    }

    // музыка: свой трек программы — ровно на длину ролика
    let mus_file: Option<PathBuf> = match mus {
        Music::Off => None,
        Music::Synth(st) => {
            live(true, |l| l.detail = format!("Пишу музыку под ролик: {} ({bpm:.0} BPM)…", mus.label()));
            let p = tmp.join("music.wav");
            music::render(st, total + 2.5, &p)?;
            Some(p)
        }
        Music::File(p) => Some(p.clone()),
    };

    let audio: Vec<bool> = (0..files.len()).map(|i| ss.iter().any(|s| s.img.is_none() && s.file == i) && ffmpeg::has_audio(ff, &files[i])).collect();
    let mut args: Vec<String> = Vec::new();
    // номера входов: (кусок, подпись)
    let mut inp: Vec<(usize, Option<usize>)> = Vec::new();
    let mut next = 0usize;
    for (i, s) in ss.iter().enumerate() {
        let main = next;
        next += 1;
        match &s.img {
            Some(p) => {
                args.extend(["-loop".to_string(), "1".into(), "-framerate".into(), "60".into(), "-t".into(), format!("{:.3}", lens_hint(s) + 0.3), "-i".into()]);
                args.push(p.to_string_lossy().into_owned());
            }
            None => {
                args.extend(["-threads".to_string(), "2".into(), "-ss".into(), format!("{:.3}", s.a), "-t".into(), format!("{:.3}", s.b - s.a + 0.1), "-i".into()]);
                args.push(files[s.file].to_string_lossy().into_owned());
            }
        }
        let cap = s.cap.as_ref().map(|(p, _, _)| {
            args.extend(["-loop".to_string(), "1".into(), "-framerate".into(), "60".into(), "-t".into(), format!("{:.3}", lens[i] + 0.3), "-i".into()]);
            args.push(p.to_string_lossy().into_owned());
            next += 1;
            next - 1
        });
        inp.push((main, cap));
    }
    if let Some(m) = &mus_file {
        if matches!(mus, Music::File(_)) {
            args.extend(["-stream_loop".into(), "-1".into(), "-ss".into(), format!("{mus_off:.3}")]);
        }
        args.push("-i".into());
        args.push(m.to_string_lossy().into_owned());
    }

    let mut g = String::new();
    for (i, s) in ss.iter().enumerate() {
        let l = lens[i];
        let (k, ck) = inp[i];
        if s.img.is_some() {
            // заставка/концовка: картинка с лёгким наездом, без звука
            g += &format!(
                "[{k}:v]fps=60,scale={ow}:{oh},setsar=1,format=yuv420p,\
                 zoompan=z='1+0.05*it/{l:.3}':x='iw/2-(iw/zoom/2)':y='ih/2-(ih/zoom/2)':d=1:s={ow}x{oh}:fps=60,\
                 tpad=stop_mode=clone:stop_duration=2,trim=duration={l:.3},setpts=PTS-STARTPTS,settb=AVTB,fps=60[v{i}];\n\
                 anullsrc=r=48000:cl=stereo,atrim=duration={l:.3},aformat=sample_fmts=fltp:channel_layouts=stereo[a{i}];\n"
            );
            continue;
        }
        let mut v = format!(
            "[{k}:v]setpts=PTS-STARTPTS,fps=60,scale={ow}:{oh}:force_original_aspect_ratio=decrease:flags=bicubic,\
             pad={ow}:{oh}:(ow-iw)/2:(oh-ih)/2,setsar=1,format=yuv420p"
        );
        if !s.hits.is_empty() {
            // плавный наезд: быстро въезжаем (~0,15 с) и медленно отъезжаем (~0,6 с)
            let bumps: Vec<String> = s
                .hits
                .iter()
                .map(|h| {
                    let c = h + 0.08;
                    format!("if(lt(it,{c:.3}),exp(-pow((it-{c:.3})/0.07,2)),exp(-pow((it-{c:.3})/0.45,2)))")
                })
                .collect();
            v += &format!(
                ",zoompan=z='1+0.2*({})':x='iw/2-(iw/zoom/2)':y='ih/2-(ih/zoom/2)':d=1:s={ow}x{oh}:fps=60",
                bumps.join("+")
            );
        }
        let flash: Vec<String> = s.hits.iter().map(|h| format!("0.14*exp(-pow((t-{h:.3})/0.05,2))")).collect();
        v += &format!(
            ",eq=contrast=1.06:saturation=1.22:gamma=0.98:brightness='{}':eval=frame,unsharp=5:5:0.45",
            if flash.is_empty() { "0".to_string() } else { flash.join("+") }
        );
        if let Some((x, y)) = s.slow {
            v += &format!(",setpts='if(lt(T,{x:.3}),T,if(lt(T,{y:.3}),{x:.3}+(T-{x:.3})*{SLOW},T+{e:.3}))/TB'", e = (y - x) * (SLOW - 1.0));
        }
        v += &format!(",fps=60,tpad=stop_mode=clone:stop_duration=2,trim=duration={l:.3},setpts=PTS-STARTPTS,settb=AVTB,fps=60");
        match (ck, &s.cap) {
            (Some(ci), Some((_, _, ch))) => {
                let e = (l - 0.3).min(3.2).max(0.6);
                v += &format!(
                    "[w{i}];\n[w{i}][{ci}:v]overlay=x=(W-w)/2:y=H*0.8-{h2}:enable='between(t,0.25,{e:.3})':eof_action=pass,format=yuv420p,settb=AVTB,fps=60[v{i}];\n",
                    h2 = ch / 2
                );
            }
            _ => v += &format!("[v{i}];\n"),
        }
        g += &v;
        if audio[s.file] {
            let fmt = "aresample=48000,aformat=sample_fmts=fltp:channel_layouts=stereo";
            match s.slow {
                Some((x, y)) => {
                    g += &format!(
                        "[{k}:a]asetpts=PTS-STARTPTS,{fmt},asplit=3[p{i}a][p{i}b][p{i}c];\n\
                         [p{i}a]atrim=start=0:end={x:.3}[q{i}a];\n\
                         [p{i}b]atrim=start={x:.3}:end={y:.3},asetpts=PTS-STARTPTS,asetrate=24000,{fmt}[q{i}b];\n\
                         [p{i}c]atrim=start={y:.3},asetpts=PTS-STARTPTS[q{i}c];\n\
                         [q{i}a][q{i}b][q{i}c]concat=n=3:v=0:a=1,apad=pad_dur=2,atrim=duration={l:.3},asetpts=PTS-STARTPTS[a{i}];\n"
                    );
                }
                None => {
                    g += &format!("[{k}:a]asetpts=PTS-STARTPTS,{fmt},apad=pad_dur=2,atrim=duration={l:.3},asetpts=PTS-STARTPTS[a{i}];\n");
                }
            }
        } else {
            g += &format!("anullsrc=r=48000:cl=stereo,atrim=duration={l:.3},aformat=sample_fmts=fltp:channel_layouts=stereo[a{i}];\n");
        }
    }
    let (mut vp, mut ap) = ("v0".to_string(), "a0".to_string());
    let mut acc = lens[0];
    for k in 1..ss.len() {
        let d = ss[k].d;
        let off = acc - d;
        g += &format!("[{vp}][v{k}]xfade=transition={}:duration={d:.3}:offset={off:.3}[x{k}];\n", ss[k].tr);
        g += &format!("[{ap}][a{k}]acrossfade=d={d:.3}:c1=tri:c2=tri[y{k}];\n");
        vp = format!("x{k}");
        ap = format!("y{k}");
        acc += lens[k] - d;
    }
    let fo = (total - 0.7).max(0.0);
    g += &format!("[{vp}]fade=t=in:st=0:d=0.3,fade=t=out:st={fo:.3}:d=0.7,format=yuv420p[vout];\n");
    let mi = next;
    if mus_file.is_some() {
        let mv = if matches!(mus, Music::File(_)) { 0.5 } else { 0.62 };
        let mf = (total - 1.5).max(0.0);
        g += &format!(
            "[{mi}:a]aresample=48000,aformat=sample_fmts=fltp:channel_layouts=stereo,atrim=duration={total:.3},asetpts=PTS-STARTPTS,\
             volume={mv},afade=t=out:st={mf:.3}:d=1.5[m];\n\
             [{ap}]volume=0.85,asplit=2[g1][g2];\n\
             [m][g2]sidechaincompress=threshold=0.05:ratio=5:attack=10:release=300[md];\n\
             [g1][md]amix=inputs=2:duration=first:normalize=0,alimiter=limit=0.95,afade=t=out:st={fo:.3}:d=0.7[aout]"
        );
    } else {
        g += &format!("[{ap}]alimiter=limit=0.95,afade=t=out:st={fo:.3}:d=0.7[aout]");
    }
    let script = tmp.join("graph.txt");
    std::fs::write(&script, &g).map_err(|e| e.to_string())?;
    let part = tmp.join("render.mp4");
    let script_s = script.to_string_lossy().into_owned();
    args.extend(
        [
            "-filter_complex_script",
            script_s.as_str(),
            "-map",
            "[vout]",
            "-map",
            "[aout]",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-crf",
            "19",
            "-pix_fmt",
            "yuv420p",
            "-r",
            "60",
            "-c:a",
            "aac",
            "-b:a",
            "192k",
            "-movflags",
            "+faststart",
        ]
        .iter()
        .map(|s| s.to_string()),
    );
    args.push(part.to_string_lossy().into_owned());
    let t0 = Instant::now();
    let r = ffmpeg::run(ff, &args, total, |p| {
        live(false, |l| {
            l.stage = format!("Собираю ролик: {:.0}%", p * 100.0);
            l.detail = format!(
                "{} кусков · {:.0} с · музыка: {} · замедления, наезды, переходы в такт · {:.0} с",
                ss.len(),
                total,
                mus.label(),
                t0.elapsed().as_secs_f32()
            );
            l.progress = 0.9 + 0.1 * p;
        })
    });
    if let Err(e) = r {
        // в CI и для разбора: сохраняем граф рядом с логом
        let _ = std::fs::copy(&script, std::env::temp_dir().join("AutoClicker-ff-graph.txt"));
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(e);
    }
    let out = out_name(files);
    if std::fs::rename(&part, &out).is_err() {
        std::fs::copy(&part, &out).map_err(|e| format!("не получилось сохранить ролик: {e}"))?;
    }
    let _ = std::fs::remove_dir_all(&tmp);
    Ok(out)
}
