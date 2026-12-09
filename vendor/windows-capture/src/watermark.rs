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
}

struct Inner {
    context: ID2D1DeviceContext,
    rt: ID2D1RenderTarget,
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
        unsafe {
            let dxgi: IDXGIDevice = device.cast()?;
            let d2d: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let d2d_device = d2d.CreateDevice(&dxgi)?;
            let context = d2d_device.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            let rt: ID2D1RenderTarget = context.cast()?;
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
            text_format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            text_format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            // слишком длинные названия — с многоточием, а не обрубком
            let sign = write.CreateEllipsisTrimmingSign(&text_format)?;
            text_format.SetTrimming(
                &DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 },
                &sign,
            )?;
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let mk_brush = |c: D2D1_COLOR_F| -> windows::core::Result<ID2D1Brush> {
                let b = rt.CreateSolidColorBrush(&c, None)?;
                b.cast::<ID2D1Brush>()
            };
            let chip_brush = mk_brush(D2D1_COLOR_F { r: 0.03, g: 0.03, b: 0.04, a: 0.66 })?;
            let text_brush = mk_brush(D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.97 })?;
            let letter_bg = mk_brush(D2D1_COLOR_F { r: 0.93, g: 0.77, b: 0.45, a: 1.0 })?;
            let letter_fg = mk_brush(D2D1_COLOR_F { r: 0.14, g: 0.10, b: 0.04, a: 1.0 })?;
            Ok(Self {
                context,
                rt,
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

    fn icon_for(&mut self, name: &str, icon: &(Vec<u8>, u32, u32)) -> windows::core::Result<Option<(ID2D1Bitmap, f32, f32)>> {
        let key = icon_key(name, icon);
        if let Some(c) = &self.icon {
            if c.key == key {
                return Ok(Some((c.bitmap.clone(), c.w, c.h)));
            }
        }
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

    fn layout_for(&mut self, name: &str, max_w: f32, row_h: f32) -> windows::core::Result<(IDWriteTextLayout, f32)> {
        let max_w_bits = max_w.to_bits();
        if let Some(c) = &self.layout {
            if c.name == name && c.max_w_bits == max_w_bits {
                return Ok((c.layout.clone(), c.width));
            }
        }
        let wide: Vec<u16> = name.encode_utf16().collect();
        let layout = unsafe { self.write.CreateTextLayout(&wide, &self.text_format, max_w, row_h)? };
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe { layout.GetMetrics(&mut m)? };
        let width = m.width.min(max_w);
        self.layout = Some(LayoutCache { name: name.to_string(), max_w_bits, layout: layout.clone(), width });
        Ok((layout, width))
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

        let (layout, tw) = self.layout_for(name, text_w_max, chip_h)?;
        let has_icon = data.icon.is_some();
        let icon_part = if has_icon { icon_sz + gap } else { 0.0 };
        let chip_w = pad_x + icon_part + tw + pad_x;
        let (x0, y0) = (margin, hf - chip_h - margin);

        let icon_prepared = match &data.icon {
            Some(icon) => self.icon_for(name, icon)?,
            None => None,
        };

        unsafe {
            self.context.SetTarget(&target);
            self.rt.BeginDraw();
        }
        let res = (|| -> windows::core::Result<()> {
            // всё рисование ниже — unsafe вызовы Direct2D
            unsafe {
            // плашка
            let chip_rect = D2D_RECT_F { left: x0, top: y0, right: x0 + chip_w, bottom: y0 + chip_h };
            let rr = D2D1_ROUNDED_RECT { rect: chip_rect, radiusX: radius, radiusY: radius };
            self.rt.FillRoundedRectangle(&rr, &self.chip_brush);
            let mut tx = x0 + pad_x;
            // иконка или первая буква на золотом кружке
            match icon_prepared {
                Some((bmp, _, _)) => {
                    let iy = y0 + (chip_h - icon_sz) / 2.0;
                    let dest = D2D_RECT_F { left: tx, top: iy, right: tx + icon_sz, bottom: iy + icon_sz };
                    self.rt.DrawBitmap(&bmp, Some(&dest as *const _), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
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
                    self.rt.FillRoundedRectangle(&rr3, &self.letter_bg);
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
                    self.rt.DrawTextLayout(Vector2 { x: tx, y: iy }, &init_layout, &self.letter_fg, D2D1_DRAW_TEXT_OPTIONS_NONE);
                    tx += icon_sz + gap;
                }
            }
            // название (лейаут с многоточием, если не влезло)
            self.rt.DrawTextLayout(Vector2 { x: tx, y: y0 }, &layout, &self.text_brush, D2D1_DRAW_TEXT_OPTIONS_NONE);
            Ok(())
            }
        })();
        unsafe {
            let _ = self.rt.EndDraw(None, None);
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
        let Some(data) = data else { return };
        let Ok(mut g) = self.inner.lock() else { return };
        if g.is_none() {
            // устройство достаём из текстуры — чтобы знак работал и на вторичных девайсах
            let Ok(device) = device_of(texture) else { return };
            match Inner::new(&device, height) {
                Ok(i) => *g = Some(i),
                Err(_) => return, // знак — не главное, запись важнее
            }
        }
        if let Some(inner) = g.as_mut() {
            if inner.draw(texture, rgba, width, height, &data).is_err() {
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
