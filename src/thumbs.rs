//! Миниатюры записей для списка «Твои записи»: картинка из видео + длительность и размер.
//! Грузятся в отдельном потоке по одной, кэшируются; окно перерисовывается, когда готово.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicIsize, Ordering::Relaxed};
use std::sync::mpsc::{channel, Sender};
use std::sync::Mutex;

use windows::core::Interface;
use windows::Graphics::Imaging::{
    BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat, BitmapTransform, ColorManagementMode, ExifOrientationMode,
};
use windows::Storage::FileProperties::{ThumbnailMode, ThumbnailOptions, ThumbnailType};
use windows::Storage::StorageFile;
use windows::Storage::Streams::IRandomAccessStream;

use crate::clipedit::{self, TICKS};
use crate::gfx::Img;

/// Что знаем о записи.
#[derive(Clone, Default)]
pub struct Info {
    pub img: Option<Img>,
    /// длительность, с (0 — неизвестно)
    pub secs: f64,
    pub w: u32,
    pub h: u32,
    pub bytes: u64,
}

enum Slot {
    Loading,
    Ready(Info),
}

static CACHE: Mutex<Option<HashMap<PathBuf, Slot>>> = Mutex::new(None);
static TX: Mutex<Option<Sender<PathBuf>>> = Mutex::new(None);
static HWND: AtomicIsize = AtomicIsize::new(0);

pub fn set_notify(hwnd: isize) {
    HWND.store(hwnd, Relaxed);
}

/// Миниатюра записи (если уже есть). Нет — поставить в очередь и вернуть None.
pub fn get(p: &Path) -> Option<Info> {
    let mut g = CACHE.lock().ok()?;
    let map = g.get_or_insert_with(HashMap::new);
    match map.get(p) {
        Some(Slot::Ready(i)) => return Some(i.clone()),
        Some(Slot::Loading) => return None,
        None => {}
    }
    map.insert(p.to_path_buf(), Slot::Loading);
    drop(g);
    if let Ok(mut t) = TX.lock() {
        if t.is_none() {
            let (tx, rx) = channel::<PathBuf>();
            let _ = std::thread::Builder::new().name("thumbs".into()).spawn(move || {
                while let Ok(p) = rx.recv() {
                    let info = load(&p);
                    if let Ok(mut g) = CACHE.lock() {
                        g.get_or_insert_with(HashMap::new).insert(p, Slot::Ready(info));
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
            let _ = tx.send(p.to_path_buf());
        }
    }
    None
}

/// Забыть запись (файл перезаписан/удалён).
pub fn forget(p: &Path) {
    if let Ok(mut g) = CACHE.lock() {
        if let Some(m) = g.as_mut() {
            m.remove(p);
        }
    }
}

/// Картинка из файла (превью из чата ИИ): декодируем как есть, максимум `maxw` по ширине.
pub fn image_file(p: &Path, maxw: u32) -> Option<Img> {
    let file = StorageFile::GetFileFromPathAsync(&clipedit::hs(p)).and_then(|a| a.join()).ok()?;
    let ras: IRandomAccessStream = file.OpenReadAsync().ok()?.join().ok()?.cast().ok()?;
    decode(&ras, maxw).ok().filter(|i| i.w > 0 && i.h > 0)
}

fn decode(ras: &IRandomAccessStream, maxw: u32) -> windows::core::Result<Img> {
    let dec = BitmapDecoder::CreateAsync(ras)?.join()?;
    let (pw, ph) = (dec.PixelWidth()?, dec.PixelHeight()?);
    let tf = BitmapTransform::new()?;
    let (mut ow, mut oh) = (pw, ph);
    if pw > maxw {
        ow = maxw;
        oh = ((ph as u64 * maxw as u64) / pw.max(1) as u64).max(1) as u32;
        tf.SetScaledWidth(ow)?;
        tf.SetScaledHeight(oh)?;
    }
    let data = dec
        .GetPixelDataTransformedAsync(
            BitmapPixelFormat::Bgra8,
            BitmapAlphaMode::Ignore,
            &tf,
            ExifOrientationMode::IgnoreExifOrientation,
            ColorManagementMode::DoNotColorManage,
        )?
        .join()?
        .DetachPixelData()?;
    let px: Vec<u32> = data
        .chunks_exact(4)
        .map(|c| 0xFF00_0000 | (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32)
        .collect();
    if px.len() < (ow * oh) as usize {
        return Err(windows::core::Error::from(windows::Win32::Foundation::E_FAIL));
    }
    Ok(Img { w: ow as i32, h: oh as i32, px })
}

fn load(p: &Path) -> Info {
    let mut info = Info { bytes: std::fs::metadata(p).map(|m| m.len()).unwrap_or(0), ..Default::default() };
    let Ok(file) = StorageFile::GetFileFromPathAsync(&clipedit::hs(p)).and_then(|a| a.join()) else {
        return info;
    };
    // длительность и размер — из свойств файла (быстро)
    if let Ok(vp) = file.Properties().and_then(|pr| pr.GetVideoPropertiesAsync()).and_then(|a| a.join()) {
        info.secs = vp.Duration().map(|d| d.Duration as f64 / TICKS as f64).unwrap_or(0.0);
        info.w = vp.Width().unwrap_or(0);
        info.h = vp.Height().unwrap_or(0);
    }
    // миниатюра Проводника (Windows сама кэширует)
    let shell = (|| -> windows::core::Result<Img> {
        let t = file.GetThumbnailAsync(ThumbnailMode::SingleItem, 256, ThumbnailOptions::ResizeThumbnail)?.join()?;
        if t.Type()? != ThumbnailType::Image {
            return Err(windows::core::Error::from(windows::Win32::Foundation::E_FAIL));
        }
        let ras: IRandomAccessStream = t.cast()?;
        decode(&ras, 256)
    })();
    info.img = match shell {
        Ok(i) if !looks_black(&i) => Some(i),
        // свежая запись — Проводник ещё не знает её: кадр через редактор (секунда от начала)
        _ => clipedit::open(p).ok().and_then(|o| {
            let t = (TICKS).min(o.dur / 3);
            clipedit::thumb(&o, t).ok().map(|i| if i.w > 256 { i.fit(256, 256) } else { i })
        }),
    };
    if info.secs <= 0.0 {
        if let Ok(o) = clipedit::open(p) {
            info.secs = o.dur as f64 / TICKS as f64;
            info.w = o.w;
            info.h = o.h;
        }
    }
    info
}

/// Почти чёрная картинка (первый кадр, заставка) — лучше взять другой кадр.
fn looks_black(i: &Img) -> bool {
    if i.px.is_empty() {
        return true;
    }
    let step = (i.px.len() / 400).max(1);
    let (mut s, mut n) = (0u64, 0u64);
    for p in i.px.iter().step_by(step) {
        s += ((p & 0xFF) + ((p >> 8) & 0xFF) + ((p >> 16) & 0xFF)) as u64;
        n += 1;
    }
    s / n.max(1) < 3 * 10
}
