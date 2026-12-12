//! Водяной знак прямо в кадре записи: иконка игры (округлённая) и название
//! в левом нижнем углу. Рисуется через Direct2D в кэшированную поверхность
//! кодировщика — это делает снятый кадр «готовым», FPS игры не страдает.
//! Любая ошибка — знак не рисуется, запись идёт как раньше.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use windows::core::{Interface, HSTRING};
use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D_SIZE_U, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D1_ALPHA_MODE_IGNORE, D2D1_ALPHA_MODE_PREMULTIPLIED};
use windows_numerics::Vector2;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D11::{ID3D11Device, ID3D11Texture2D};
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R8G8B8A8_UNORM};
use windows::Win32::Graphics::Dxgi::{IDXGIDevice, IDXGISurface};

/// Трассировка для CI (включается переменной AC_TRACE=1; у пользователей не пишет ничего).
/// Знак обязан оставлять след: раньше любое сбой рисование было молчаливым, и знак «просто не было видно».
fn wm_trace(s: &str) {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !*ON.get_or_init(|| std::env::var_os("AC_TRACE").is_some()) {
        return;
    }
    use std::io::Write;
    let p = std::env::temp_dir().join("autoclicker-trace.txt");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
        let _ = writeln!(f, "watermark: {s}");
    }
}

/// Ошибка отрисовки повторяется каждый кадр — пишем не чаще, чем надо.
fn wm_log_err(n: &std::sync::atomic::AtomicU64, what: &str, e: &dyn std::fmt::Display) {
    use std::sync::atomic::Ordering::Relaxed;
    let c = n.fetch_add(1, Relaxed) + 1;
    if c <= 5 || c % 600 == 0 {
        wm_trace(&format!("{what} (попытка #{c}): {e}"));
    }
}

static WM_INNER_ERR: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static WM_DRAW_ERR: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static WM_NEW_ERR: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static WM_NODATA: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Что рисовать. Заменяется из другого потока на лету (например, при телепорте в другую игру).
#[derive(Clone)]
pub struct WatermarkData {
    /// название игры (например, «Crossroads»)
    pub name: String,
    /// иконка: прямые RGBA-байты R,G,B,A, w×h; фон может быть прозрачным
    pub icon: Option<(Vec<u8>, u32, u32)>,
}

/// Клонируемый дескриптор: по одному на обработчик захвата и на запись.
#[derive(Clone)]
pub struct Watermark(Arc<Mutex<Option<WatermarkData>>>);

impl Watermark {
    pub fn new(data: Option<WatermarkData>) -> Self {
        Self(Arc::new(Mutex::new(data)))
    }
    pub fn set(&self, data: Option<WatermarkData>) {
        if let Ok(mut g) = self.0.lock() {
            *g = data;
        }
    }
    pub fn clear(&self) {
        self.set(None);
    }
}

struct IconCache {
    key: u64,
    bitmap: ID2D1Bitmap,
    w: f32,
    h: f32,
}

struct LayoutCache {
    name: String,
    max_w_bits: u32,
    layout: IDWriteTextLayout,
    width: f32,
    /// высота строки (с верхними/нижними выносами) — чтобы отцентровать текст по плашке
    height: f32,
}

struct Inner {
    context: ID2D1DeviceContext,
    write: IDWriteFactory,
    text_format: IDWriteTextFormat,
    /// битмапы под кольцо текстур кодировщика (ключ — указатель на текстуру)
    targets: HashMap<usize, ID2D1Image>,
    chip_brush: ID2D1Brush,
    text_brush: ID2D1Brush,
    letter_bg: ID2D1Brush,
    letter_fg: ID2D1Brush,
    icon: Option<IconCache>,
    layout: Option<LayoutCache>,
}

/// Точный бокс-фильтр: каждый выходной пиксель — усредненное по площади содержимое исходного прямоугольника.
/// Direct2D такого фильтра сам не делает (только билинейный), поэтому при сильном уменьшении
/// иконка «квадратила» — сначала сжимаем самостоятельно, потом рисуем.
/// Прямая альфа усредняется корректно: цвета взвешиваются альфой (иначе на полупрозрачных краях «белая каша» и тёмная бахрома).
fn downsample_box(src: &[u8], sw: u32, sh: u32, dw: u32, dh: u32) -> Vec<u8> {
    let (sw, sh) = (sw as i64, sh as i64);
    let (sx, sy) = (sw as f64 / dw as f64, sh as f64 / dh as f64);
    let mut out = vec![0u8; (dw as usize) * (dh as usize) * 4];
    for dy in 0..dh as i64 {
        let y0 = dy as f64 * sy;
        let y1 = (dy as f64 + 1.0) * sy;
        let iy0 = y0.floor() as i64;
        let iy1 = y1.ceil() as i64;
        for dx in 0..dw as i64 {
            let x0 = dx as f64 * sx;
            let x1 = (dx as f64 + 1.0) * sx;
            let ix0 = x0.floor() as i64;
            let ix1 = x1.ceil() as i64;
            let mut pr = [0f64; 3];
            let mut pa = 0f64;
            let mut wsum = 0f64;
            for iy in iy0.max(0)..iy1.max(1).min(sh) {
                let ey = (y1.min((iy + 1) as f64) - y0.max(iy as f64)).max(0.0);
                if ey <= 0.0 {
                    continue;
                }
                for ix in ix0.max(0)..ix1.max(1).min(sw) {
                    let ex = (x1.min((ix + 1) as f64) - x0.max(ix as f64)).max(0.0);
                    if ex <= 0.0 {
                        continue;
                    }
                    let w = ex * ey;
                    let i = ((iy * sw + ix) * 4) as usize;
                    let a = src[i + 3] as f64;
                    pr[0] += src[i] as f64 * (a / 255.0) * w;
                    pr[1] += src[i + 1] as f64 * (a / 255.0) * w;
                    pr[2] += src[i + 2] as f64 * (a / 255.0) * w;
                    pa += a * w;
                    wsum += w;
                }
            }
            let o = ((dy * dw as i64 + dx) * 4) as usize;
            let a = if wsum > 0.0 { pa / wsum } else { 0.0 };
            out[o + 3] = a.round().clamp(0.0, 255.0) as u8;
            if pa > 0.0 {
                // обратно из премультивного среднего в прямую альфу
                out[o] = (pr[0] / (pa / 255.0)).round().clamp(0.0, 255.0) as u8;
                out[o + 1] = (pr[1] / (pa / 255.0)).round().clamp(0.0, 255.0) as u8;
                out[o + 2] = (pr[2] / (pa / 255.0)).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
}

fn icon_key(name: &str, icon: &(Vec<u8>, u32, u32)) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    let mut mix = |b: &[u8]| {
        for &x in b {
            h ^= x as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
    };
    mix(name.as_bytes());
    mix(&icon.0.len().to_le_bytes());
    mix(&icon.1.to_le_bytes());
    mix(&icon.2.to_le_bytes());
    mix(&icon.0[..icon.0.len().min(256)]);
    if icon.0.len() > 256 {
        mix(&icon.0[icon.0.len() - 256..]);
    }
    h
}

impl Inner {
    fn new(device: &ID3D11Device, height: u32) -> windows::core::Result<Self> {
        match Self::new_impl(device, height) {
            Ok(i) => Ok(i),
            Err(e) => {
                wm_trace(&format!("создание ядра знака не удалось: {e}"));
                Err(e)
            }
        }
    }

    fn new_impl(device: &ID3D11Device, height: u32) -> windows::core::Result<Self> {
        unsafe {
            let dxgi: IDXGIDevice = device.cast()?;
            let d2d: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let d2d_device = d2d.CreateDevice(&dxgi)?;
            // рисуем прямо через ID2D1DeviceContext (он сам — полноценный render target):
            // раньше был cast к ID2D1RenderTarget, и если бы он не сработал — знак молча пропал бы
            let context = d2d_device.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            // размер шрифта — от высоты кадра (1080p → ~30px)
            let font_px = (height as f32 * 0.027).clamp(15.0, 40.0);
            let text_format = write.CreateTextFormat(
                &HSTRING::from("Segoe UI Semibold"),
                None::<&IDWriteFontCollection>,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                font_px,
                &HSTRING::from("ru-RU"),
            )?;
            text_format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING)?;
            // рисуем с выравниванием по верхней кромке и центрируем сами — так буква стоит
            // ровно по центру плашки, без лишней «лесенки» от ведущей строки
            text_format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;
            text_format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            // слишком длинные названия — с многоточием, а не обрубком
            let sign = write.CreateEllipsisTrimmingSign(&text_format)?;
            text_format.SetTrimming(
                &DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 },
                &sign,
            )?;
            context.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let mk_brush = |c: D2D1_COLOR_F| -> windows::core::Result<ID2D1Brush> {
                let b = context.CreateSolidColorBrush(&c, None)?;
                b.cast::<ID2D1Brush>()
            };
            let chip_brush = mk_brush(D2D1_COLOR_F { r: 0.03, g: 0.03, b: 0.04, a: 0.66 })?;
            let text_brush = mk_brush(D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.97 })?;
            let letter_bg = mk_brush(D2D1_COLOR_F { r: 0.93, g: 0.77, b: 0.45, a: 1.0 })?;
            let letter_fg = mk_brush(D2D1_COLOR_F { r: 0.14, g: 0.10, b: 0.04, a: 1.0 })?;
            Ok(Self {
                context,
                write,
                text_format,
                targets: HashMap::new(),
                chip_brush,
                text_brush,
                letter_bg,
                letter_fg,
                icon: None,
                layout: None,
            })
        }
    }

    fn target_for(&mut self, texture: &ID3D11Texture2D, rgba: bool) -> windows::core::Result<ID2D1Image> {
        let key = texture.as_raw() as usize;
        if let Some(b) = self.targets.get(&key) {
            return Ok(b.clone());
        }
        let surface: IDXGISurface = texture.cast()?;
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: if rgba { DXGI_FORMAT_R8G8B8A8_UNORM } else { DXGI_FORMAT_B8G8R8A8_UNORM },
                alphaMode: D2D1_ALPHA_MODE_IGNORE,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            colorContext: Default::default(),
        };
        let bmp = unsafe { self.context.CreateBitmapFromDxgiSurface(&surface, Some(&props as *const _))? };
        let img: ID2D1Image = bmp.cast()?;
        self.targets.insert(key, img.clone());
        Ok(img)
    }

    fn icon_for(&mut self, name: &str, icon: &(Vec<u8>, u32, u32), target_px: f32) -> windows::core::Result<Option<(ID2D1Bitmap, f32, f32)>> {
        // готовим иконку не больше, чем в 2 раза больше её размера на экране —
        // прямой билинейный DrawBitmap так сильно не фильтрует и «квадратит»
        let (iw, ih) = (icon.1, icon.2);
        let want = (target_px * 2.0).ceil().max(8.0);
        let scale = (want / iw.min(ih) as f32).min(1.0);
        let (tw, th) = (((iw as f32 * scale).round().max(1.0)) as u32, ((ih as f32 * scale).round().max(1.0)) as u32);
        let key = icon_key(name, icon) ^ ((tw as u64) << 32) ^ th as u64;
        if let Some(c) = &self.icon {
            if c.key == key {
                return Ok(Some((c.bitmap.clone(), c.w, c.h)));
            }
        }
        let small = if scale < 1.0 { downsample_box(&icon.0, iw, ih, tw, th) } else { icon.0.clone() };
        let icon = (small, tw, th);
        let icon = &icon;
        // скругляем углы иконок «под squircle» (как в записях Medal) + прямые alpha → premult,
        // иначе на тёмной плашке будет белая каша
        let (iw, ih) = (icon.1 as i32, icon.2 as i32);
        let r = ((iw.min(ih) as f32 * 0.22).round().max(4.0) as i32).min(iw / 2).min(ih / 2);
        let mut pm = Vec::with_capacity(icon.0.len());
        for (idx, px) in icon.0.chunks_exact(4).enumerate() {
            let x = (idx as i32) % iw;
            let y = (idx as i32) / iw;
            let cx = x.clamp(r, iw - 1 - r);
            let cy = y.clamp(r, ih - 1 - r);
            let (dx, dy) = ((x - cx) as f32, (y - cy) as f32);
            let dist = (dx * dx + dy * dy).sqrt();
            let corner = x < r && y < r || x >= iw - r && y < r || x < r && y >= ih - r || x >= iw - r && y >= ih - r;
            // мягкий край 1px на скруглении (за один проход)
            let edge = if corner { (r as f32 + 0.5 - dist).clamp(0.0, 1.0) } else { 1.0 };
            let a = (px[3] as f32 * edge).round() as u32;
            let (r8, g8, b8) = (px[0] as u32, px[1] as u32, px[2] as u32);
            pm.extend_from_slice(&[(r8 * a / 255) as u8, (g8 * a / 255) as u8, (b8 * a / 255) as u8, a as u8]);
        }
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_R8G8B8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
            colorContext: Default::default(),
        };
        let size = D2D_SIZE_U { width: icon.1, height: icon.2 };
        let bmp = unsafe { self.context.CreateBitmap(size, Some(pm.as_ptr() as *const _), icon.1 * 4, &props)? };
        let bmp: ID2D1Bitmap = bmp.cast()?;
        self.icon = Some(IconCache { key, bitmap: bmp.clone(), w: icon.1 as f32, h: icon.2 as f32 });
        Ok(Some((bmp, icon.1 as f32, icon.2 as f32)))
    }

    fn layout_for(&mut self, name: &str, max_w: f32, row_h: f32) -> windows::core::Result<(IDWriteTextLayout, f32, f32)> {
        let max_w_bits = max_w.to_bits();
        if let Some(c) = &self.layout {
            if c.name == name && c.max_w_bits == max_w_bits {
                return Ok((c.layout.clone(), c.width, c.height));
            }
        }
        let wide: Vec<u16> = name.encode_utf16().collect();
        let layout = unsafe { self.write.CreateTextLayout(&wide, &self.text_format, max_w, row_h)? };
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe { layout.GetMetrics(&mut m)? };
        let width = m.width.min(max_w);
        let height = m.height.max(1.0);
        self.layout = Some(LayoutCache { name: name.to_string(), max_w_bits, layout: layout.clone(), width, height });
        Ok((layout, width, height))
    }

    fn draw(&mut self, texture: &ID3D11Texture2D, rgba: bool, width: u32, height: u32, data: &WatermarkData) -> windows::core::Result<()> {
        let name = data.name.trim();
        if name.is_empty() {
            return Ok(());
        }
        let target = self.target_for(texture, rgba)?;
        let hf = height as f32;
        let chip_h = (hf * 0.062).clamp(40.0, 96.0);
        let margin = (hf * 0.035).clamp(18.0, 56.0);
        let pad_x = chip_h * 0.36;
        let icon_sz = chip_h * 0.70;
        let gap = chip_h * 0.26;
        let radius = chip_h * 0.34;
        let text_w_max = (width as f32) * 0.40;

        let (layout, tw, th) = self.layout_for(name, text_w_max, chip_h)?;
        let has_icon = data.icon.is_some();
        let icon_part = if has_icon { icon_sz + gap } else { 0.0 };
        let chip_w = pad_x + icon_part + tw + pad_x;
        let (x0, y0) = (margin, hf - chip_h - margin);
        // текст — ровно по центру плашки: верх = середина плашки минус половина высоты строки,
        // плюс чуть-чуть вниз (оптически центр буквы лежит ниже геометрического)
        let text_y = y0 + (chip_h - th) / 2.0 + th * 0.055;

        let icon_prepared = match &data.icon {
            Some(icon) => self.icon_for(name, icon, icon_sz)?,
            None => None,
        };

        unsafe {
            self.context.SetTarget(&target);
            self.context.BeginDraw();
        }
        let res = (|| -> windows::core::Result<()> {
            // всё рисование ниже — unsafe вызовы Direct2D
            unsafe {
            // плашка
            let chip_rect = D2D_RECT_F { left: x0, top: y0, right: x0 + chip_w, bottom: y0 + chip_h };
            let rr = D2D1_ROUNDED_RECT { rect: chip_rect, radiusX: radius, radiusY: radius };
            self.context.FillRoundedRectangle(&rr, &self.chip_brush);
            let mut tx = x0 + pad_x;
            // иконка или первая буква на золотом кружке
            match icon_prepared {
                Some((bmp, _, _)) => {
                    let iy = y0 + (chip_h - icon_sz) / 2.0;
                    let dest = D2D_RECT_F { left: tx, top: iy, right: tx + icon_sz, bottom: iy + icon_sz };
                    self.context.DrawBitmap(&bmp, Some(&dest as *const _), 1.0, D2D1_INTERPOLATION_MODE_LINEAR, None, None);
                    tx += icon_sz + gap;
                }
                None => {
                    let letter = name.chars().next().map(|c| c.to_uppercase().collect::<String>()).unwrap_or_else(|| "?".into());
                    let iy = y0 + (chip_h - icon_sz) / 2.0;
                    let rr3 = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F { left: tx, top: iy, right: tx + icon_sz, bottom: iy + icon_sz },
                        radiusX: icon_sz * 0.30,
                        radiusY: icon_sz * 0.30,
                    };
                    self.context.FillRoundedRectangle(&rr3, &self.letter_bg);
                    let init_format = self.write.CreateTextFormat(
                        &HSTRING::from("Segoe UI Semibold"),
                        None::<&IDWriteFontCollection>,
                        DWRITE_FONT_WEIGHT_SEMI_BOLD,
                        DWRITE_FONT_STYLE_NORMAL,
                        DWRITE_FONT_STRETCH_NORMAL,
                        icon_sz * 0.62,
                        &HSTRING::from("ru-RU"),
                    )?;
                    init_format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
                    init_format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                    init_format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                    let wide: Vec<u16> = letter.encode_utf16().collect();
                    let init_layout = self.write.CreateTextLayout(&wide, &init_format, icon_sz, icon_sz)?;
                    self.context.DrawTextLayout(Vector2 { X: tx, Y: iy }, &init_layout, &self.letter_fg, D2D1_DRAW_TEXT_OPTIONS_NONE);
                    tx += icon_sz + gap;
                }
            }
            // название (лейаут с многоточием, если не влезло)
            self.context.DrawTextLayout(Vector2 { X: tx, Y: text_y }, &layout, &self.text_brush, D2D1_DRAW_TEXT_OPTIONS_NONE);
            Ok(())
            }
        })();
        unsafe {
            let _ = self.context.EndDraw(None, None);
        }
        res
    }
}

/// Рисует знак в кэшированную поверхность кодировщика сразу после копирования кадра.
pub(crate) struct WatermarkDrawer {
    handle: Watermark,
    inner: Mutex<Option<Inner>>,
}

impl WatermarkDrawer {
    pub(crate) fn new(handle: Watermark) -> Self {
        Self { handle, inner: Mutex::new(None) }
    }

    /// Забыть кэш целевых битмапов (кольцо текстур пересоздано).
    pub(crate) fn clear_targets(&self) {
        if let Ok(mut g) = self.inner.lock() {
            if let Some(i) = g.as_mut() {
                i.targets.clear();
            }
        }
    }

    pub(crate) fn draw(&self, texture: &ID3D11Texture2D, rgba: bool, width: u32, height: u32) {
        let data = self.handle.0.lock().ok().and_then(|g| g.clone());
        let Some(data) = data else {
            let n = WM_NODATA.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
            if n == 1 || n % 6000 == 0 {
                wm_trace("нет данных о игре — знак не рисуется (игра не определена или знак выключен)");
            }
            return;
        };
        let Ok(mut g) = self.inner.lock() else {
            wm_log_err(&WM_INNER_ERR, "mutex знака испорчен", &"занят");
            return;
        };
        if g.is_none() {
            // устройство достаём из текстуры — чтобы знак работал и на вторичных девайсах
            match device_of(texture).and_then(|device| Inner::new(&device, height)) {
                Ok(i) => *g = Some(i),
                Err(e) => {
                    wm_log_err(&WM_NEW_ERR, "ядро знака не создано", &e);
                    return;
                }
            }
        }
        if let Some(inner) = g.as_mut() {
            if let Err(e) = inner.draw(texture, rgba, width, height, &data) {
                wm_log_err(&WM_DRAW_ERR, "рисование знака не удалось", &e);
                // D2D отвалился — забыть цели, следующий кадр начнёт сначала
                inner.targets.clear();
                inner.icon = None;
                inner.layout = None;
            }
        }
    }
}

fn device_of(texture: &ID3D11Texture2D) -> windows::core::Result<ID3D11Device> {
    use windows::Win32::Graphics::Direct3D11::ID3D11DeviceChild;
    let child: ID3D11DeviceChild = texture.cast()?;
    unsafe { child.GetDevice() }
}

// ---------------- самопроверка (для CI) ----------------

/// Самопроверка знака на программной видеокарте (WARP) — без железа.
/// Заливает кадр «маджента», рисует знак с иконкой, считывает пиксели, кладёт кадр в BMP.
/// Возвращает «OK …» или описание, что не так. Проверяет и плашки, и текст.
pub fn self_test(path: &std::path::Path) -> Result<String, String> {
    use windows::Win32::Foundation::HMODULE;
    use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL, D3D_FEATURE_LEVEL_11_0};
    use windows::Win32::Graphics::Direct3D11::*;
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
    use windows::core::Interface;

    const W: u32 = 1280;
    const H: u32 = 720;

    unsafe {
        // WARP — программная видеокарта, есть в любой Windows (и на CI-раннере без GPU)
        let flags = [D3D_FEATURE_LEVEL_11_0];
        let mut dev = None;
        let mut fl = D3D_FEATURE_LEVEL::default();
        let mut ctx = None;
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_WARP,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&flags),
            D3D11_SDK_VERSION,
            Some(&mut dev),
            Some(&mut fl),
            Some(&mut ctx),
        )
        .map_err(|e| format!("WARP-устройство не создалось: {e}"))?;
        let device = dev.ok_or("WARP: устройство пустое")?;
        let ctx = ctx.ok_or("WARP: контекст пустой")?;

        // текстура ровно как кольцо кодировщика: RT | SHADER_RESOURCE, DEFAULT usage
        let desc = D3D11_TEXTURE2D_DESC {
            Width: W,
            Height: H,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let mut tex = None;
        device.CreateTexture2D(&desc, None, Some(&mut tex)).map_err(|e| format!("текстура знака: {e}"))?;
        let tex = tex.ok_or("текстура знака пустая")?;
        let mut rtv = None;
        device.CreateRenderTargetView(&tex, None, Some(&mut rtv)).map_err(|e| format!("RTV: {e}"))?;
        let rtv = rtv.ok_or("RTV пустой")?;
        ctx.ClearRenderTargetView(&rtv, &[0.78, 0.0, 0.78, 1.0]);
        ctx.Flush();

        // знак: название + иконка 64×64 (красный круг на прозрачном)
        let mut icon = vec![0u8; 64 * 64 * 4];
        for y in 0..64i32 {
            for x in 0..64i32 {
                let (dx, dy) = (x - 32, y - 32);
                if dx * dx + dy * dy <= 28 * 28 {
                    let o = ((y * 64 + x) * 4) as usize;
                    icon[o] = 60;
                    icon[o + 1] = 40;
                    icon[o + 2] = 220;
                    icon[o + 3] = 255;
                }
            }
        }
        let wm = Watermark::new(Some(WatermarkData { name: "Crossroads".to_string(), icon: Some((icon, 64, 64)) }));
        let drawer = WatermarkDrawer::new(wm);
        drawer.draw(&tex, false, W, H);
        ctx.Flush();

        // читаем кадр обратно
        let staging = D3D11_TEXTURE2D_DESC {
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
            ..desc
        };
        let mut stag = None;
        device.CreateTexture2D(&staging, None, Some(&mut stag)).map_err(|e| format!("staging: {e}"))?;
        let stag = stag.ok_or("staging пустой")?;
        let src_r: windows::Win32::Graphics::Direct3D11::ID3D11Resource = tex.cast().map_err(|e| e.to_string())?;
        let dst_r: windows::Win32::Graphics::Direct3D11::ID3D11Resource = stag.cast().map_err(|e| e.to_string())?;
        ctx.CopyResource(&dst_r, &src_r);
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        ctx.Map(&stag, 0, D3D11_MAP_READ, 0, Some(&mut mapped)).map_err(|e| format!("Map: {e}"))?;
        let base = mapped.pData as *const u8;
        let pitch = mapped.RowPitch as usize;
        let mut changed_bl = 0u32;
        let mut white = 0u32;
        let mut buf = vec![0u8; (W as usize) * 4 * (H as usize)];
        for y in 0..H as usize {
            let row = std::slice::from_raw_parts(base.add(y * pitch), W as usize * 4);
            buf[y * W as usize * 4..(y + 1) * W as usize * 4].copy_from_slice(row);
            for x in 0..W as usize {
                let b = row[x * 4] as i32;
                let g = row[x * 4 + 1] as i32;
                let r = row[x * 4 + 2] as i32;
                let is_bg = (r - 199).abs() <= 24 && g <= 36 && (b - 199).abs() <= 24;
                if !is_bg && x < (W / 2) as usize && y > (H * 3 / 5) as usize {
                    changed_bl += 1;
                }
                if r > 200 && g > 200 && b > 200 {
                    white += 1;
                }
            }
        }
        ctx.Unmap(&stag, 0);

        write_bmp(path, W, H, W as usize * 4, &buf)?;
        if changed_bl < 800 {
            return Err(format!("плашка знака не нашлась в левом нижнем углу (пикселей {changed_bl}, нужно ≥ 800) — см. wm-test.bmp"));
        }
        if white < 25 {
            return Err(format!("текст знака не нашёлся (белых пикселей {white}, нужно ≥ 25) — см. wm-test.bmp"));
        }
        Ok(format!("плашка {changed_bl} px, текст {white} px"))
    }
}

/// 32-битный BMP (сверху вниз) — для проверки глазами, ничего не перекодируем.
fn write_bmp(path: &std::path::Path, w: u32, h: u32, pitch: usize, src: &[u8]) -> Result<(), String> {
    let row = w as usize * 4;
    let img = row * h as usize;
    let mut out = Vec::with_capacity(54 + img);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&((54 + img) as u32).to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(w as i32).to_le_bytes());
    out.extend_from_slice(&(-(h as i32)).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&(img as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    for y in 0..h as usize {
        out.extend_from_slice(&src[y * pitch..y * pitch + row]);
    }
    std::fs::write(path, out).map_err(|e| format!("BMP не записался {}: {e}", path.display()))
}
