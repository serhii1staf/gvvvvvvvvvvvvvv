//! Редактор записей: обрезать начало/конец, вырезать кусок из середины и сохранить.
//! Работает через Windows.Media.Editing (тот же движок, что у «Фотографий»/«Видеоредактора»
//! Windows): кадры для предпросмотра и сохранение с аппаратным кодировщиком.
//! Всё тяжёлое — в отдельном потоке, окно программы не подвисает.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicIsize, Ordering::Relaxed};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Mutex;

use windows::core::{Interface, HSTRING};
use windows::Foundation::TimeSpan;
use windows::Graphics::Imaging::{
    BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat, BitmapTransform, ColorManagementMode, ExifOrientationMode,
};
use windows::Media::Editing::{MediaClip, MediaComposition, MediaTrimmingPreference, VideoFramePrecision};
use windows::Media::MediaProperties::MediaEncodingProfile;
use windows::Media::Transcoding::TranscodeFailureReason;
use windows::Storage::Streams::IRandomAccessStream;
use windows::Storage::StorageFile;
use windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::gfx::Img;

/// Сообщение главному окну: у редактора есть новости (`take`).
pub const WM_APP_EDIT: u32 = 0x8000 + 31;

/// 100-нс тики в секунде (так Windows меряет время видео).
pub const TICKS: i64 = 10_000_000;

pub enum Cmd {
    Open(PathBuf),
    /// кадр в момент (тики)
    Thumb(i64),
    /// сохранить: куски (начало, конец) в тиках, которые оставить
    Save(Vec<(i64, i64)>),
    /// склеить записи по порядку в один ролик
    Join(Vec<PathBuf>),
}

pub enum Reply {
    /// файл открыт: длительность (тики), ширина, высота
    Opened(i64, u32, u32),
    Thumb(i64, Img),
    Saved(PathBuf),
    Failed(String),
}

static NOTIFY: AtomicIsize = AtomicIsize::new(0);
static REPLIES: Mutex<Vec<Reply>> = Mutex::new(Vec::new());
static TX: Mutex<Option<Sender<Cmd>>> = Mutex::new(None);

pub fn set_notify(hwnd: isize) {
    NOTIFY.store(hwnd, Relaxed);
}

fn reply(r: Reply) {
    if let Ok(mut v) = REPLIES.lock() {
        v.push(r);
    }
    let h = NOTIFY.load(Relaxed);
    if h != 0 {
        unsafe {
            PostMessageW(h as _, WM_APP_EDIT, 0, 0);
        }
    }
}

pub fn take() -> Vec<Reply> {
    REPLIES.lock().map(|mut v| std::mem::take(&mut *v)).unwrap_or_default()
}

/// Отправить команду рабочему потоку (запускается при первой команде).
pub fn send(c: Cmd) {
    let Ok(mut g) = TX.lock() else { return };
    if g.is_none() {
        let (tx, rx) = channel();
        std::thread::spawn(move || worker(rx));
        *g = Some(tx);
    }
    if let Some(tx) = g.as_ref() {
        let _ = tx.send(c);
    }
}

pub(crate) struct Opened {
    path: PathBuf,
    pub(crate) file: StorageFile,
    clip: MediaClip,
    comp: MediaComposition,
    pub(crate) dur: i64,
    pub(crate) w: u32,
    pub(crate) h: u32,
}

pub(crate) fn hs(p: &Path) -> HSTRING {
    HSTRING::from(p.to_string_lossy().as_ref())
}

pub(crate) fn open(p: &Path) -> windows::core::Result<Opened> {
    let file = StorageFile::GetFileFromPathAsync(&hs(p))?.join()?;
    let clip = MediaClip::CreateFromFileAsync(&file)?.join()?;
    let dur = clip.OriginalDuration()?.Duration;
    let (mut w, mut h) = (1280u32, 720u32);
    if let Ok(prof) = MediaEncodingProfile::CreateFromFileAsync(&file).and_then(|a| a.join()) {
        if let Ok(v) = prof.Video() {
            w = v.Width().unwrap_or(w).max(2);
            h = v.Height().unwrap_or(h).max(2);
        }
    }
    let comp = MediaComposition::new()?;
    comp.Clips()?.Append(&clip)?;
    Ok(Opened { path: p.to_path_buf(), file, clip, comp, dur, w, h })
}

pub(crate) fn thumb(o: &Opened, t: i64) -> windows::core::Result<Img> {
    // кадр шириной до 640 (для предпросмотра хватает)
    thumb_w(o, t, 640)
}

/// Кадр шириной до `maxw` (маленький — быстрее, для ИИ-монтажа).
pub(crate) fn thumb_w(o: &Opened, t: i64, maxw: u32) -> windows::core::Result<Img> {
    let tw = o.w.min(maxw) as i32;
    let th = ((o.h as i64 * tw as i64) / o.w.max(1) as i64).max(2) as i32;
    let t = t.clamp(0, (o.dur - TICKS / 30).max(0));
    let st = o.comp.GetThumbnailAsync(TimeSpan { Duration: t }, tw, th, VideoFramePrecision::NearestFrame)?.join()?;
    let ras: IRandomAccessStream = st.cast()?;
    let dec = BitmapDecoder::CreateAsync(&ras)?.join()?;
    let (pw, ph) = (dec.PixelWidth()? as i32, dec.PixelHeight()? as i32);
    let data = dec
        .GetPixelDataTransformedAsync(
            BitmapPixelFormat::Bgra8,
            BitmapAlphaMode::Ignore,
            &BitmapTransform::new()?,
            ExifOrientationMode::IgnoreExifOrientation,
            ColorManagementMode::DoNotColorManage,
        )?
        .join()?
        .DetachPixelData()?;
    let px: Vec<u32> = data
        .chunks_exact(4)
        .map(|c| 0xFF00_0000 | (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32)
        .collect();
    if px.len() < (pw * ph) as usize {
        return Err(windows::core::Error::from(windows::Win32::Foundation::E_FAIL));
    }
    Ok(Img { w: pw, h: ph, px })
}

fn out_path(src: &Path) -> PathBuf {
    let dir = src.parent().map(Path::to_path_buf).unwrap_or_default();
    let stem = src.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "видео".into());
    let mut n = 1;
    loop {
        let p = dir.join(if n == 1 { format!("{stem} — монтаж.mp4") } else { format!("{stem} — монтаж {n}.mp4") });
        if !p.exists() {
            return p;
        }
        n += 1;
    }
}

fn save(o: &Opened, keep: &[(i64, i64)]) -> Result<PathBuf, String> {
    let werr = |e: windows::core::Error| e.message().to_string();
    let comp = MediaComposition::new().map_err(werr)?;
    let mut total = 0i64;
    let mut parts: Vec<(PathBuf, f64, f64)> = Vec::new();
    for &(a, b) in keep {
        let (a, b) = (a.clamp(0, o.dur), b.clamp(0, o.dur));
        if b - a < TICKS / 10 {
            continue;
        }
        let c = MediaClip::CreateFromFileAsync(&o.file).and_then(|x| x.join()).map_err(werr)?;
        c.SetTrimTimeFromStart(TimeSpan { Duration: a }).map_err(werr)?;
        c.SetTrimTimeFromEnd(TimeSpan { Duration: o.dur - b }).map_err(werr)?;
        comp.Clips().and_then(|v| v.Append(&c)).map_err(werr)?;
        total += b - a;
        parts.push((o.path.clone(), a as f64 / TICKS as f64, b as f64 / TICKS as f64));
    }
    if total == 0 {
        return Err("Нечего сохранять — выделен пустой кусок".into());
    }
    let out = render(&comp, out_path(&o.path), &o.file)?;
    // выстрелы (для ИИ-монтажа) переезжают в обрезку
    crate::rec::carry_marks(&parts, &out);
    Ok(out)
}

/// Склеить записи по порядку. Новый файл — «Склейка.mp4» («Склейка 2.mp4»…) в папке первой записи.
fn join(paths: &[PathBuf]) -> Result<PathBuf, String> {
    let werr = |e: windows::core::Error| e.message().to_string();
    if paths.len() < 2 {
        return Err("Выбери хотя бы две записи".into());
    }
    let comp = MediaComposition::new().map_err(werr)?;
    let mut first: Option<StorageFile> = None;
    let mut parts: Vec<(PathBuf, f64, f64)> = Vec::new();
    for p in paths {
        let f = StorageFile::GetFileFromPathAsync(&hs(p)).and_then(|a| a.join()).map_err(|e| {
            format!("Не открылась запись {}: {}", p.file_name().map(|n| n.to_string_lossy()).unwrap_or_default(), e.message())
        })?;
        let c = MediaClip::CreateFromFileAsync(&f).and_then(|a| a.join()).map_err(werr)?;
        let d = c.OriginalDuration().map(|t| t.Duration as f64 / TICKS as f64).unwrap_or(0.0);
        parts.push((p.clone(), 0.0, d));
        comp.Clips().and_then(|v| v.Append(&c)).map_err(werr)?;
        if first.is_none() {
            first = Some(f);
        }
    }
    let first = first.ok_or_else(|| "Нет записей".to_string())?;
    let dir = paths[0].parent().map(Path::to_path_buf).unwrap_or_default();
    let mut n = 1;
    let out = loop {
        let p = dir.join(if n == 1 { "Склейка.mp4".to_string() } else { format!("Склейка {n}.mp4") });
        if !p.exists() {
            break p;
        }
        n += 1;
    };
    let out = render(&comp, out, &first)?;
    crate::rec::carry_marks(&parts, &out);
    Ok(out)
}

/// «Повтор»: склеить куски по порядку и оставить последние `secs` секунд (движок Windows).
pub(crate) fn concat_tail(paths: &[PathBuf], secs: f64, out: PathBuf) -> Result<PathBuf, String> {
    let werr = |e: windows::core::Error| e.message().to_string();
    let comp = MediaComposition::new().map_err(werr)?;
    let mut clips: Vec<(MediaClip, i64)> = Vec::new();
    let mut first: Option<StorageFile> = None;
    let mut total = 0i64;
    for p in paths {
        let f = StorageFile::GetFileFromPathAsync(&hs(p)).and_then(|a| a.join()).map_err(werr)?;
        let c = MediaClip::CreateFromFileAsync(&f).and_then(|a| a.join()).map_err(werr)?;
        let d = c.OriginalDuration().map(|t| t.Duration).unwrap_or(0);
        total += d;
        clips.push((c, d));
        if first.is_none() {
            first = Some(f);
        }
    }
    let first = first.ok_or_else(|| "Нет кусков записи".to_string())?;
    let mut cut = (total - (secs * TICKS as f64) as i64).max(0);
    for (c, d) in &clips {
        if cut >= *d {
            cut -= d;
            continue;
        }
        if cut > 0 {
            c.SetTrimTimeFromStart(TimeSpan { Duration: cut }).map_err(werr)?;
            cut = 0;
        }
        comp.Clips().and_then(|v| v.Append(c)).map_err(werr)?;
    }
    render(&comp, out, &first)
}

pub(crate) fn render(comp: &MediaComposition, out: PathBuf, like: &StorageFile) -> Result<PathBuf, String> {
    std::fs::File::create(&out).map_err(|e| format!("Не получилось создать файл: {e}"))?;
    let res = (|| -> windows::core::Result<TranscodeFailureReason> {
        let of = StorageFile::GetFileFromPathAsync(&hs(&out))?.join()?;
        match MediaEncodingProfile::CreateFromFileAsync(like).and_then(|a| a.join()) {
            Ok(prof) => comp.RenderToFileWithProfileAsync(&of, MediaTrimmingPreference::Precise, &prof)?.join(),
            Err(_) => comp.RenderToFileAsync(&of)?.join(),
        }
    })();
    match res {
        Ok(r) if r == TranscodeFailureReason::None => Ok(out),
        Ok(r) => {
            let _ = std::fs::remove_file(&out);
            Err(format!("Windows не смогла сохранить видео (код {})", r.0))
        }
        Err(e) => {
            let _ = std::fs::remove_file(&out);
            Err(format!("Windows не смогла сохранить видео: {}", e.message()))
        }
    }
}

fn worker(rx: Receiver<Cmd>) {
    let mut cur: Option<Opened> = None;
    while let Ok(first) = rx.recv() {
        // из пачки запросов кадров берём только последний (ползунок двигают быстро)
        let mut cmds = vec![first];
        while let Ok(c) = rx.try_recv() {
            cmds.push(c);
        }
        let last_thumb = cmds.iter().rposition(|c| matches!(c, Cmd::Thumb(_)));
        for (i, c) in cmds.into_iter().enumerate() {
            match c {
                Cmd::Open(p) => match open(&p) {
                    Ok(o) => {
                        reply(Reply::Opened(o.dur, o.w, o.h));
                        match thumb(&o, 0) {
                            Ok(img) => reply(Reply::Thumb(0, img)),
                            Err(e) => reply(Reply::Failed(format!("Кадр не открылся: {}", e.message()))),
                        }
                        cur = Some(o);
                    }
                    Err(e) => {
                        cur = None;
                        reply(Reply::Failed(format!("Видео не открылось: {}", e.message())));
                    }
                },
                Cmd::Thumb(t) => {
                    if Some(i) != last_thumb {
                        continue;
                    }
                    if let Some(o) = cur.as_ref() {
                        match thumb(o, t) {
                            Ok(img) => reply(Reply::Thumb(t, img)),
                            Err(e) => reply(Reply::Failed(format!("Кадр не открылся: {}", e.message()))),
                        }
                    }
                }
                Cmd::Join(list) => {
                    reply(match join(&list) {
                        Ok(p) => Reply::Saved(p),
                        Err(e) => Reply::Failed(e),
                    });
                }
                Cmd::Save(keep) => {
                    if let Some(o) = cur.as_ref() {
                        reply(match save(o, &keep) {
                            Ok(p) => Reply::Saved(p),
                            Err(e) => Reply::Failed(e),
                        });
                    }
                }
            }
        }
    }
}

/// «1:05»
pub fn fmt_time(t: i64) -> String {
    // 0:05 — целые секунды, без десятых долей
    let ds = (t.max(0) / (TICKS / 10)) as u64;
    format!("{}:{:02}", ds / 600, (ds / 10) % 60)
}
