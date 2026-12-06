//! ИИ-монтаж: ИИ пересматривает записи по кадрам (что происходит: убийство, смерть, бой, меню…),
//! по идее пользователя составляет план (какие куски, в каком порядке, подписи, переходы),
//! а программа собирает ролик через Windows.Media.Editing: заставка с заголовком, вспышки
//! и затемнения между кусками, подписи поверх видео, финальная надпись.
//! Всё в отдельном потоке; ход работы пишется в чат ИИ-помощника.

use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::Duration;

use windows::Foundation::{Rect, TimeSpan};
use windows::Media::Editing::{MediaClip, MediaComposition, MediaOverlay, MediaOverlayLayer};
use windows::Storage::StorageFile;
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::*;

use crate::ai::{self, Role};
use crate::clipedit::{self, TICKS};
use crate::gfx::{self, Img};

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

pub fn start(cfg: ai::Cfg, files: Vec<PathBuf>, idea: String) {
    if files.is_empty() {
        note("⚠ Нет записей для монтажа — сначала запиши игру (вкладка «Запись»).");
        return;
    }
    if BUSY.swap(true, Relaxed) {
        note("Я уже монтирую ролик — дождись, пожалуйста, конца.");
        return;
    }
    let _ = std::thread::Builder::new().name("montage".into()).spawn(move || {
        match run(&cfg, &files, &idea) {
            Ok(p) => {
                let name = p.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
                note(format!(
                    "✓ Монтаж готов: «{name}». Он первый в списке во вкладке «Запись» — нажми на него, чтобы посмотреть. \
                     Не понравилось — опиши, что поменять, и я соберу заново."
                ));
                if let Ok(mut d) = DONE.lock() {
                    *d = Some(p);
                }
            }
            Err(e) => note(format!("⚠ Монтаж не получился: {e}")),
        }
        BUSY.store(false, Relaxed);
    });
}

/// Кадр, который посмотрел ИИ.
#[derive(Clone)]
struct Frame {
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
}

struct Plan {
    title: String,
    subtitle: String,
    segs: Vec<Seg>,
    outro: String,
}

/// Отпечаток кадра: 48×27 оттенков серого.
fn signature(img: &Img) -> Vec<u8> {
    let (w, h) = (48i32, 27i32);
    let mut v = Vec::with_capacity((w * h) as usize);
    for y in 0..h {
        for x in 0..w {
            let sx = (x * img.w / w).min(img.w - 1);
            let sy = (y * img.h / h).min(img.h - 1);
            let p = img.px[(sy * img.w + sx) as usize];
            let l = ((p & 0xFF) * 3 + ((p >> 8) & 0xFF) * 6 + ((p >> 16) & 0xFF)) / 10;
            v.push(l as u8);
        }
    }
    v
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
    // без ключа модели и так перебираются по кругу — долго ждать незачем
    let tries = if cfg.provider == 0 && !images.is_empty() { 2 } else { 5 };
    for attempt in 0..tries {
        match ai::complete(cfg, system, user, images, max_tokens) {
            Ok(t) => return Ok(t),
            Err(e) => {
                let wait = e.contains("45 секунд") || e.contains("лимит") || e.contains("429") || e.contains("ошибка 5");
                last = e;
                if !wait || attempt + 1 == tries {
                    break;
                }
                if attempt == 0 {
                    note("Сервер ИИ просит подождать — жду минуту и продолжаю (без ключа бывает медленно).");
                }
                std::thread::sleep(Duration::from_secs(50));
            }
        }
    }
    Err(last)
}

const SEE: &str = "Ты — монтажёр игровых видео. Тебе дают кадры из записи игры (чаще всего Roblox, часто шутеры). \
По каждому кадру определи, что происходит. Смотри на ленту убийств (kill feed, обычно справа сверху), надписи вроде \
«Eliminated», «Killed», «You killed», «+100», «Headshot», «Victory», экран смерти, «You died», «Respawn», камеру на \
убийце, попадания, взрывы, стрельбу, прицеливание, меню и загрузку. Ответь ТОЛЬКО JSON-массивом без пояснений: \
[{\"i\": номер кадра, \"event\": \"kill|death|fight|shoot|explosion|win|menu|walk|other\", \"score\": 0-10 (насколько \
момент зрелищный для монтажа), \"note\": \"3–8 слов по-русски, что видно\"}]";

const PLAN: &str = "Ты — профессиональный монтажёр коротких игровых роликов (TikTok, YouTube Shorts). По описанию кадров \
собери план монтажа по идее пользователя. Ответь ТОЛЬКО JSON-объектом без пояснений: \
{\"title\": \"заголовок на заставке (до 28 символов) или пусто\", \"subtitle\": \"подзаголовок (до 40 символов) или пусто\", \
\"segments\": [{\"file\": номер записи с 1, \"start\": секунды, \"end\": секунды, \"caption\": \"подпись на экране до 32 \
символов или пусто\", \"transition\": \"cut|flash|fade\"}], \"outro\": \"финальная надпись или пусто\"}. \
Правила: куски по 2–10 секунд и только внутри длительности записи; вокруг убийства бери 3 с до и 1–2 с после; порядок — \
как лучше по идее (обычно по времени); flash — перед эффектными моментами, fade — смена сцены, cut — обычная склейка; \
подписи короткие, в стиле и на языке идеи; общая длина — как просит пользователь, иначе 20–60 с; если ярких моментов \
мало — бери лучшие по score; меню и загрузку не бери.";

fn run(cfg: &ai::Cfg, files: &[PathBuf], idea: &str) -> Result<PathBuf, String> {
    // 1. открыть записи
    let mut opened = Vec::new();
    for p in files {
        let o = clipedit::open(p).map_err(|e| {
            format!("не открылась запись {}: {}", p.file_name().map(|n| n.to_string_lossy()).unwrap_or_default(), e.message())
        })?;
        opened.push(o);
    }
    let durs: Vec<f64> = opened.iter().map(|o| o.dur as f64 / TICKS as f64).collect();
    let total: f64 = durs.iter().sum();
    if total < 1.0 {
        return Err(format!("записи слишком короткие ({total:.2} с)"));
    }

    // 2. кадры: примерно раз в 1,5 с, но не больше 64 на всё (иначе бесплатный ИИ будет думать вечность)
    let budget = ((total / 1.5).round() as usize).clamp(8, 64);
    let mut shots: Vec<(usize, f64)> = Vec::new();
    for (fi, d) in durs.iter().enumerate() {
        let n = ((budget as f64 * d / total).round() as usize).max(2);
        for k in 0..n {
            shots.push((fi, (k as f64 + 0.5) * d / n as f64));
        }
    }
    note(format!(
        "🎬 Начинаю монтаж: {} запис{}, всего {}. Смотрю {} кадров — ищу убийства, смерти и лучшие моменты…",
        files.len(),
        if files.len() == 1 { "ь" } else { "и" },
        fmt_t(total),
        shots.len()
    ));

    // 3. достать кадры; у каждого — маленький «отпечаток» для оценки движения
    // без ключа кадры смотрят бесплатные модели Qwen-VL / Qwen 3.5 (OVHcloud), с ключом — модель провайдера
    let vision = cfg.provider == 0 || !cfg.key.trim().is_empty();
    let mut grabbed: Vec<(usize, f64, Img, Vec<u8>)> = Vec::new();
    for &(fi, t) in &shots {
        if let Ok(img) = clipedit::thumb(&opened[fi], (t * TICKS as f64) as i64) {
            let sig = signature(&img);
            grabbed.push((fi, t, img, sig));
        }
    }
    if grabbed.is_empty() {
        return Err("не получилось достать кадры из видео".into());
    }
    // движение: насколько кадр отличается от предыдущего в той же записи (бой, взрывы, повороты камеры)
    let mut motion = vec![0f64; grabbed.len()];
    for i in 1..grabbed.len() {
        if grabbed[i].0 == grabbed[i - 1].0 {
            let (a, b) = (&grabbed[i].3, &grabbed[i - 1].3);
            let d: u64 = a.iter().zip(b).map(|(x, y)| (*x as i32 - *y as i32).unsigned_abs() as u64).sum();
            motion[i] = d as f64 / a.len().max(1) as f64;
        }
    }
    if grabbed.len() > 1 && grabbed[1].0 == grabbed[0].0 {
        motion[0] = motion[1];
    }
    let mut sorted = motion.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let rank = |m: f64| -> i32 {
        let pos = sorted.iter().filter(|x| **x < m).count() as f64 / sorted.len().max(1) as f64;
        (pos * 10.0).round() as i32
    };
    let mut frames: Vec<Frame> = grabbed
        .iter()
        .enumerate()
        .map(|(i, g)| {
            let sc = rank(motion[i]);
            Frame {
                file: g.0,
                t: g.1,
                event: if sc >= 7 { "fight".into() } else { "other".into() },
                score: sc,
                note: if sc >= 8 { "много движения".into() } else if sc <= 2 { "спокойно".into() } else { String::new() },
            }
        })
        .collect();

    if !vision {
        note(
            "Ключ для выбранного провайдера не вставлен, поэтому лучшие моменты ищу сам — по движению и смене картинки. \
             Выбери «Без ключа» во вкладке «ИИ-помощник» → «⚙ Ключ и модель» — тогда кадры посмотрит бесплатная ИИ.",
        );
    } else {
        // 4. ИИ смотрит кадры пачками по 8
        let mut seen_any = false;
        let mut maxw = 512;
        let mut per = 8usize;
        let mut i0 = 0usize;
        while i0 < grabbed.len() {
            let chunk = &grabbed[i0..(i0 + per).min(grabbed.len())];
            let mut imgs = Vec::new();
            let mut list = String::new();
            for (k, g) in chunk.iter().enumerate() {
                if let Some(j) = jpeg(&g.2, maxw) {
                    imgs.push(j);
                }
                list += &format!("Кадр {}: запись {}, время {}\n", k + 1, g.0 + 1, fmt_t(g.1));
            }
            note(format!("ИИ смотрит кадры {}–{} из {}…", i0 + 1, i0 + chunk.len(), grabbed.len()));
            let user = format!("Кадры по порядку (картинки ниже в том же порядке):\n{list}");
            match ask(cfg, SEE, &user, &imgs, 900) {
                Ok(ans) => {
                    let arr = json_part(&ans, '[', ']').and_then(|v| v.as_array().cloned()).unwrap_or_default();
                    for k in 0..chunk.len() {
                        let item = arr
                            .iter()
                            .find(|v| v.get("i").and_then(|x| x.as_u64()) == Some(k as u64 + 1))
                            .or_else(|| arr.get(k));
                        if let Some(v) = item {
                            seen_any = true;
                            let f = &mut frames[i0 + k];
                            f.event = v.get("event").and_then(|x| x.as_str()).unwrap_or("other").to_lowercase();
                            f.score = (v.get("score").and_then(|x| x.as_f64()).unwrap_or(3.0).round() as i32).clamp(0, 10);
                            f.note = v.get("note").and_then(|x| x.as_str()).unwrap_or("").to_string();
                        }
                    }
                    i0 += chunk.len();
                }
                Err(e) if (e.contains("413") || e.contains("too long") || e.contains("too large")) && maxw > 256 => {
                    // слишком большой запрос — кадры поменьше и по 4
                    maxw = 256;
                    per = 4;
                }
                Err(e) => {
                    if !seen_any && i0 == 0 {
                        note(format!("ИИ не смог посмотреть кадры ({e}) — ищу лучшие моменты сам, по движению."));
                        break;
                    }
                    note(format!("Часть кадров ИИ не посмотрел ({e}) — для них оцениваю по движению."));
                    i0 += chunk.len();
                }
            }
        }
    }
    if frames.is_empty() {
        return Err("не получилось достать кадры из видео".into());
    }
    let kills = frames.iter().filter(|f| f.event == "kill").count();
    let deaths = frames.iter().filter(|f| f.event == "death").count();
    let bright = frames.iter().filter(|f| f.score >= 7).count();
    note(if vision {
        format!("Посмотрел. Нашёл: убийств — {kills}, смертей — {deaths}, ярких моментов — {bright}. Придумываю монтаж по твоей идее…")
    } else {
        format!("Оценил {} кадров: самых динамичных моментов — {bright}. ИИ придумывает монтаж по твоей идее…", frames.len())
    });

    // 4. план монтажа
    let mut desc = String::new();
    for (i, p) in files.iter().enumerate() {
        desc += &format!(
            "{}) {} — длительность {:.1} с\n",
            i + 1,
            p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
            durs[i]
        );
    }
    let mut fl = String::new();
    for f in &frames {
        fl += &format!("{}, {:.1}, {}, {}, {}\n", f.file + 1, f.t, f.event, f.score, f.note);
    }
    let idea_txt = if idea.trim().is_empty() { "Сделай клёвый динамичный монтаж лучших моментов." } else { idea.trim() };
    let user = format!(
        "Идея пользователя: {idea_txt}\n\nЗаписи:\n{desc}\nКадры (запись, время в секундах, событие, оценка 0-10, что видно):\n{fl}"
    );
    let plan = match ask(cfg, PLAN, &user, &[], 1800).ok().and_then(|t| parse_plan(&t, &durs)) {
        Some(p) => p,
        None => {
            note("ИИ не прислал понятный план — собираю сам по лучшим моментам.");
            auto_plan(&frames, &durs)
        }
    };
    if plan.segs.is_empty() {
        return Err("не нашлось кусков для ролика".into());
    }
    let len: f64 = plan.segs.iter().map(|s| s.b - s.a).sum();
    let mut steps = String::new();
    for (i, s) in plan.segs.iter().enumerate().take(12) {
        steps += &format!(
            "\n{}. запись {}, {}–{}{}",
            i + 1,
            s.file + 1,
            fmt_t(s.a),
            fmt_t(s.b),
            if s.caption.is_empty() { String::new() } else { format!(" · «{}»", s.caption) }
        );
    }
    note(format!(
        "План: {}{} кусков, ~{:.0} с.{steps}\nСобираю видео (видеокарта пересжимает — обычно быстрее, чем длится ролик)…",
        if plan.title.is_empty() { String::new() } else { format!("заставка «{}», ", plan.title) },
        plan.segs.len(),
        len
    ));

    // 5. сборка
    build(&opened, files, &plan)
}

fn parse_plan(t: &str, durs: &[f64]) -> Option<Plan> {
    let v = json_part(t, '{', '}')?;
    let s = |k: &str, n: usize| -> String {
        v.get(k).and_then(|x| x.as_str()).unwrap_or("").trim().chars().take(n).collect()
    };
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
        segs.push(Seg {
            file: f as usize,
            a,
            b: b.min(a + 30.0),
            caption: it.get("caption").and_then(|x| x.as_str()).unwrap_or("").trim().chars().take(40).collect(),
            tr: it.get("transition").and_then(|x| x.as_str()).unwrap_or("cut").to_lowercase(),
        });
        if segs.len() >= 30 {
            break;
        }
    }
    if segs.is_empty() {
        return None;
    }
    Some(Plan { title: s("title", 32), subtitle: s("subtitle", 48), segs, outro: s("outro", 40) })
}

/// Запасной план без ИИ: куски вокруг лучших моментов.
fn auto_plan(frames: &[Frame], durs: &[f64]) -> Plan {
    let mut best: Vec<&Frame> =
        frames.iter().filter(|f| f.score >= 6 || matches!(f.event.as_str(), "kill" | "death" | "win")).collect();
    if best.is_empty() {
        let mut all: Vec<&Frame> = frames.iter().collect();
        all.sort_by(|a, b| b.score.cmp(&a.score));
        best = all.into_iter().take(4).collect();
    }
    best.sort_by(|a, b| (a.file, a.t).partial_cmp(&(b.file, b.t)).unwrap_or(std::cmp::Ordering::Equal));
    let mut segs: Vec<Seg> = Vec::new();
    for f in best {
        let (a, b) = ((f.t - 3.0).max(0.0), (f.t + 2.0).min(durs[f.file]));
        if let Some(l) = segs.last_mut() {
            if l.file == f.file && a <= l.b {
                l.b = l.b.max(b);
                continue;
            }
        }
        let caption = match f.event.as_str() {
            "kill" => "Минус один!".to_string(),
            "win" => "Победа!".to_string(),
            "death" => "Ну почти…".to_string(),
            _ => String::new(),
        };
        let tr = if f.event == "kill" { "flash" } else { "cut" };
        segs.push(Seg { file: f.file, a, b, caption, tr: tr.into() });
    }
    Plan { title: "ХАЙЛАЙТЫ".into(), subtitle: String::new(), segs, outro: String::new() }
}

// ---------- картинки для заставок и подписей ----------

/// Нарисовать GDI-картинку w×h, вернуть пиксели DIB (0xAARRGGBB, альфа от GDI не трогается).
unsafe fn gdi(w: i32, h: i32, draw: impl FnOnce(HDC)) -> Option<Vec<u32>> {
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

/// Полный кадр: тёмный фон с мягким красным светом, крупный заголовок, подзаголовок.
fn card_png(path: &Path, w: i32, h: i32, title: &str, sub: &str) -> Result<(), String> {
    let px = unsafe {
        gdi(w, h, |dc| {
            gfx::fill(dc, &RECT { left: 0, top: 0, right: w, bottom: h }, 0x0014_1210);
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

fn build(opened: &[clipedit::Opened], files: &[PathBuf], plan: &Plan) -> Result<PathBuf, String> {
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

    if !plan.title.is_empty() {
        let p = tmp.join("title.png");
        card_png(&p, vw, vh, &plan.title, &plan.subtitle)?;
        clips.Append(&image_clip(&p, 2.2)?).map_err(werr)?;
        at += 2.2;
        clips.Append(&image_clip(&black, 0.25)?).map_err(werr)?;
        at += 0.25;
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
        let c = MediaClip::CreateFromFileAsync(&o.file).and_then(|x| x.join()).map_err(werr)?;
        let (a, b) = ((s.a * TICKS as f64) as i64, (s.b * TICKS as f64) as i64);
        c.SetTrimTimeFromStart(TimeSpan { Duration: a.clamp(0, o.dur) }).map_err(werr)?;
        c.SetTrimTimeFromEnd(TimeSpan { Duration: (o.dur - b).clamp(0, o.dur) }).map_err(werr)?;
        clips.Append(&c).map_err(werr)?;
        let len = s.b - s.a;
        if !s.caption.is_empty() && len > 1.0 {
            let p = tmp.join(format!("cap{i}.png"));
            if let Ok((cw, ch)) = caption_png(&p, vh, &s.caption) {
                let show = (len - 0.4).min(2.8);
                if let Ok(cc) = image_clip(&p, show) {
                    let ov = MediaOverlay::Create(&cc).map_err(werr)?;
                    ov.SetPosition(Rect {
                        X: ((vw - cw) / 2) as f32,
                        Y: (vh as f32 * 0.80 - ch as f32 / 2.0).max(0.0),
                        Width: cw as f32,
                        Height: ch as f32,
                    })
                    .map_err(werr)?;
                    ov.SetDelay(TimeSpan { Duration: ((at + 0.25) * TICKS as f64) as i64 }).map_err(werr)?;
                    let _ = ov.SetAudioEnabled(false);
                    overlays.Append(&ov).map_err(werr)?;
                }
            }
        }
        at += len;
    }
    if !plan.outro.is_empty() {
        clips.Append(&image_clip(&black, 0.3)?).map_err(werr)?;
        let p = tmp.join("outro.png");
        card_png(&p, vw, vh, &plan.outro, "")?;
        clips.Append(&image_clip(&p, 1.8)?).map_err(werr)?;
    }
    if overlays.Size().unwrap_or(0) > 0 {
        comp.OverlayLayers().and_then(|l| l.Append(&layer)).map_err(werr)?;
    }
    let dir = files[0].parent().map(Path::to_path_buf).unwrap_or_default();
    let mut n = 1;
    let out = loop {
        let p = dir.join(if n == 1 { "ИИ-монтаж.mp4".to_string() } else { format!("ИИ-монтаж {n}.mp4") });
        if !p.exists() {
            break p;
        }
        n += 1;
    };
    let r = clipedit::render(&comp, out, &opened[0].file);
    let _ = std::fs::remove_dir_all(&tmp);
    r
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
