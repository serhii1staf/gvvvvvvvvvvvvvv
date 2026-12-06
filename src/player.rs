//! Плеер внутри редактора записей: видео со звуком прямо в окне программы.
//! Движок — Media Foundation Media Engine (тот же, что у плеера Windows), декодирует видеокарта.
//! Кадры забираются в маленькую картинку под размер превью и рисуются как обычная картинка окна.
//! Всё — в своём потоке; окно получает `WM_APP_PLAYER`, когда готов новый кадр.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicIsize, Ordering::Relaxed};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use windows::core::{implement, Interface, BSTR};
use windows::Win32::Foundation::{HMODULE, RECT};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Multithread, ID3D11Texture2D, D3D11_BIND_RENDER_TARGET,
    D3D11_BIND_SHADER_RESOURCE, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ, D3D11_SDK_VERSION,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Media::MediaFoundation::{
    IMFAttributes, IMFDXGIDeviceManager, IMFMediaEngine, IMFMediaEngineClassFactory, IMFMediaEngineNotify,
    IMFMediaEngineNotify_Impl, MFCreateAttributes, MFCreateDXGIDeviceManager, MFStartup, CLSID_MFMediaEngineClassFactory,
    MFARGB, MFSTARTUP_FULL, MF_MEDIA_ENGINE_CALLBACK, MF_MEDIA_ENGINE_DXGI_MANAGER, MF_MEDIA_ENGINE_EVENT_ENDED,
    MF_MEDIA_ENGINE_EVENT_ERROR, MF_MEDIA_ENGINE_EVENT_LOADEDMETADATA, MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, MF_VERSION,
};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};
use windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::gfx::Img;

/// Сообщение главному окну: есть новый кадр / плеер открылся / ошибка.
pub const WM_APP_PLAYER: u32 = 0x8000 + 32;

/// 100-нс тики в секунде.
const TICKS: f64 = 10_000_000.0;

pub enum Cmd {
    Open(PathBuf),
    Play,
    Pause,
    /// перейти (тики)
    Seek(i64),
    /// размер превью в пикселях (под него делаются кадры)
    Size(i32, i32),
    Close,
}

static NOTIFY: AtomicIsize = AtomicIsize::new(0);
static TX: Mutex<Option<Sender<Cmd>>> = Mutex::new(None);
static FRAME: Mutex<Option<Img>> = Mutex::new(None);
static POSTED: AtomicBool = AtomicBool::new(false);
static POS: AtomicI64 = AtomicI64::new(0);
static PLAYING: AtomicBool = AtomicBool::new(false);
static READY: AtomicBool = AtomicBool::new(false);
static ERR: Mutex<Option<String>> = Mutex::new(None);
/// плеер сломался насовсем (до следующего открытия)
static BROKEN: AtomicBool = AtomicBool::new(false);
/// плеер уже отдал хоть один кадр этого видео
static FRAMES: AtomicBool = AtomicBool::new(false);

pub fn set_notify(hwnd: isize) {
    NOTIFY.store(hwnd, Relaxed);
}

fn post() {
    if POSTED.swap(true, Relaxed) {
        return;
    }
    let h = NOTIFY.load(Relaxed);
    if h != 0 {
        unsafe {
            PostMessageW(h as _, WM_APP_PLAYER, 0, 0);
        }
    }
}

/// Последний кадр (если появился новый).
pub fn take_frame() -> Option<Img> {
    POSTED.store(false, Relaxed);
    FRAME.lock().ok().and_then(|mut g| g.take())
}

/// Текущая позиция (тики).
pub fn pos() -> i64 {
    POS.load(Relaxed)
}
pub fn playing() -> bool {
    PLAYING.load(Relaxed)
}
/// Видео открыто в плеере (кадры можно просить перемоткой).
pub fn ready() -> bool {
    READY.load(Relaxed)
}
/// Встроенный плеер не справился — пусть открывается плеер Windows.
pub fn broken() -> bool {
    BROKEN.load(Relaxed)
}
/// Плеер уже показывает кадры (картинки-превью из редактора не нужны).
pub fn frames() -> bool {
    FRAMES.load(Relaxed)
}
/// Ошибка плеера (один раз).
pub fn take_error() -> Option<String> {
    ERR.lock().ok().and_then(|mut g| g.take())
}

pub fn send(c: Cmd) {
    // кнопка сразу показывает новое состояние, не дожидаясь плеера
    match c {
        Cmd::Play => PLAYING.store(true, Relaxed),
        Cmd::Pause => PLAYING.store(false, Relaxed),
        _ => {}
    }
    if let Cmd::Open(_) | Cmd::Close = c {
        READY.store(false, Relaxed);
        BROKEN.store(false, Relaxed);
        FRAMES.store(false, Relaxed);
        PLAYING.store(false, Relaxed);
    }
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

#[derive(Default)]
struct Events {
    meta: AtomicBool,
    ended: AtomicBool,
    error: AtomicBool,
}

#[implement(IMFMediaEngineNotify)]
struct Notify {
    ev: Arc<Events>,
}

impl IMFMediaEngineNotify_Impl for Notify_Impl {
    fn EventNotify(&self, event: u32, _param1: usize, _param2: u32) -> windows::core::Result<()> {
        if event == MF_MEDIA_ENGINE_EVENT_LOADEDMETADATA.0 as u32 {
            self.ev.meta.store(true, Relaxed);
        } else if event == MF_MEDIA_ENGINE_EVENT_ENDED.0 as u32 {
            self.ev.ended.store(true, Relaxed);
        } else if event == MF_MEDIA_ENGINE_EVENT_ERROR.0 as u32 {
            self.ev.error.store(true, Relaxed);
        }
        Ok(())
    }
}

struct Engine {
    eng: IMFMediaEngine,
    dev: ID3D11Device,
    ctx: ID3D11DeviceContext,
    ev: Arc<Events>,
    _mgr: IMFDXGIDeviceManager,
    /// размер видео
    vw: u32,
    vh: u32,
    /// текстуры под кадр (w, h, рисуемая, для чтения)
    tex: Option<(u32, u32, ID3D11Texture2D, ID3D11Texture2D)>,
    last_pts: i64,
    /// когда открыли — чтобы подтолкнуть/сдаться, если видео не грузится
    opened: std::time::Instant,
    kicked: bool,
}

unsafe fn create(path: &std::path::Path) -> windows::core::Result<Engine> {
    let mut dev: Option<ID3D11Device> = None;
    let mut ctx: Option<ID3D11DeviceContext> = None;
    let flags = D3D11_CREATE_DEVICE_VIDEO_SUPPORT | D3D11_CREATE_DEVICE_BGRA_SUPPORT;
    if D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), flags, None, D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut ctx))
        .is_err()
    {
        D3D11CreateDevice(None, D3D_DRIVER_TYPE_WARP, HMODULE::default(), flags, None, D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut ctx))?;
    }
    let dev = dev.ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_FAIL))?;
    let ctx = ctx.ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_FAIL))?;
    if let Ok(mt) = dev.cast::<ID3D11Multithread>() {
        let _ = mt.SetMultithreadProtected(true);
    }
    let mut token = 0u32;
    let mut mgr: Option<IMFDXGIDeviceManager> = None;
    MFCreateDXGIDeviceManager(&mut token, &mut mgr)?;
    let mgr = mgr.ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_FAIL))?;
    mgr.ResetDevice(&dev, token)?;

    let ev = Arc::new(Events::default());
    let notify: IMFMediaEngineNotify = Notify { ev: ev.clone() }.into();
    let mut attr: Option<IMFAttributes> = None;
    MFCreateAttributes(&mut attr, 3)?;
    let attr = attr.ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_FAIL))?;
    attr.SetUnknown(&MF_MEDIA_ENGINE_DXGI_MANAGER, &mgr)?;
    attr.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &notify)?;
    attr.SetUINT32(&MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32)?;
    let fac: IMFMediaEngineClassFactory = CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_ALL)?;
    let eng = fac.CreateInstance(0, &attr)?;
    let url = BSTR::from(path.to_string_lossy().as_ref());
    eng.SetSource(&url)?;
    let _ = eng.SetVolume(1.0);
    Ok(Engine { eng, dev, ctx, ev, _mgr: mgr, vw: 0, vh: 0, tex: None, last_pts: -1, opened: std::time::Instant::now(), kicked: false })
}

impl Engine {
    /// Есть новый кадр? (S_OK — да, S_FALSE — нет)
    unsafe fn new_frame(&self) -> Option<i64> {
        let mut pts = 0i64;
        let hr = (Interface::vtable(&self.eng).OnVideoStreamTick)(Interface::as_raw(&self.eng), &mut pts);
        (hr.0 == 0).then_some(pts)
    }

    unsafe fn textures(&mut self, w: u32, h: u32) -> windows::core::Result<(ID3D11Texture2D, ID3D11Texture2D)> {
        if let Some((tw, th, a, b)) = &self.tex {
            if *tw == w && *th == h {
                return Ok((a.clone(), b.clone()));
            }
        }
        let mut d = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let mut a: Option<ID3D11Texture2D> = None;
        self.dev.CreateTexture2D(&d, None, Some(&mut a))?;
        d.Usage = D3D11_USAGE_STAGING;
        d.BindFlags = 0;
        d.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        let mut b: Option<ID3D11Texture2D> = None;
        self.dev.CreateTexture2D(&d, None, Some(&mut b))?;
        let (a, b) = (
            a.ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_FAIL))?,
            b.ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_FAIL))?,
        );
        self.tex = Some((w, h, a.clone(), b.clone()));
        Ok((a, b))
    }

    /// Забрать текущий кадр картинкой, вписанной в bw×bh.
    unsafe fn grab(&mut self, bw: i32, bh: i32) -> windows::core::Result<Img> {
        let (vw, vh) = (self.vw.max(2) as f32, self.vh.max(2) as f32);
        let k = (bw.max(16) as f32 / vw).min(bh.max(16) as f32 / vh).min(1.0);
        let w = ((vw * k) as u32).max(2) & !1;
        let h = ((vh * k) as u32).max(2) & !1;
        let (tex, stg) = self.textures(w, h)?;
        let dst = RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 };
        let black = MFARGB { rgbBlue: 0, rgbGreen: 0, rgbRed: 0, rgbAlpha: 255 };
        self.eng.TransferVideoFrame(&tex, None, &dst, Some(&black))?;
        self.ctx.CopyResource(&stg, &tex);
        let mut m = D3D11_MAPPED_SUBRESOURCE::default();
        self.ctx.Map(&stg, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
        let mut px = Vec::with_capacity((w * h) as usize);
        for y in 0..h as usize {
            let row = std::slice::from_raw_parts((m.pData as *const u8).add(y * m.RowPitch as usize), w as usize * 4);
            for c in row.chunks_exact(4) {
                // BGRA → Img (A<<24 | B<<16 | G<<8 | R)
                px.push(0xFF00_0000 | (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32);
            }
        }
        self.ctx.Unmap(&stg, 0);
        Ok(Img { w: w as i32, h: h as i32, px })
    }
}

fn fail(msg: String) {
    crate::trace(&format!("player: {msg}"));
    BROKEN.store(true, Relaxed);
    if let Ok(mut g) = ERR.lock() {
        *g = Some(msg);
    }
    READY.store(false, Relaxed);
    PLAYING.store(false, Relaxed);
    post();
}

fn worker(rx: Receiver<Cmd>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        if let Err(e) = MFStartup(MF_VERSION, MFSTARTUP_FULL) {
            fail(format!("Media Foundation не запустился: {}", e.message()));
        }
    }
    let mut cur: Option<Engine> = None;
    let (mut bw, mut bh) = (640, 360);
    let mut want_frame = false;
    // кадр после открытия/перемотки на паузе появляется не сразу — пробуем ~0,5 с
    let mut tries = 0u32;
    let mut last_post = std::time::Instant::now();
    loop {
        let wait = if PLAYING.load(Relaxed) || want_frame { 8 } else { 40 };
        match rx.recv_timeout(Duration::from_millis(wait)) {
            Ok(c) => unsafe {
                match c {
                    Cmd::Open(p) => {
                        if let Some(e) = cur.take() {
                            let _ = e.eng.Shutdown();
                        }
                        match create(&p) {
                            Ok(e) => cur = Some(e),
                            Err(e) => fail(format!("Плеер не открыл видео: {}", e.message())),
                        }
                    }
                    Cmd::Play => {
                        if cur.is_none() {
                            PLAYING.store(false, Relaxed);
                            post();
                        }
                        if let Some(e) = cur.as_ref() {
                            crate::trace(&format!("player: play (готовность {}, {}x{})", e.eng.GetReadyState(), e.vw, e.vh));
                            if e.eng.IsEnded().as_bool() {
                                let _ = e.eng.SetCurrentTime(0.0);
                            }
                            e.ev.ended.store(false, Relaxed);
                            let _ = e.eng.Play();
                            PLAYING.store(true, Relaxed);
                        }
                    }
                    Cmd::Pause => {
                        if let Some(e) = cur.as_ref() {
                            crate::trace(&format!("player: пауза ({:.2} с)", e.eng.GetCurrentTime()));
                            let _ = e.eng.Pause();
                        }
                        PLAYING.store(false, Relaxed);
                    }
                    Cmd::Seek(t) => {
                        if let Some(e) = cur.as_ref() {
                            let _ = e.eng.SetCurrentTime(t.max(0) as f64 / TICKS);
                            POS.store(t.max(0), Relaxed);
                            want_frame = true;
                        }
                    }
                    Cmd::Size(w, h) => {
                        if (w, h) != (bw, bh) {
                            bw = w;
                            bh = h;
                            want_frame = true;
                        }
                    }
                    Cmd::Close => {
                        if let Some(e) = cur.take() {
                            let _ = e.eng.Shutdown();
                        }
                        if let Ok(mut g) = FRAME.lock() {
                            *g = None;
                        }
                    }
                }
                continue; // сначала разобрать все команды
            },
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
        let Some(e) = cur.as_mut() else { continue };
        unsafe {
            if e.ev.error.swap(false, Relaxed) {
                let code = e.eng.GetError().ok().map(|er| er.GetErrorCode()).unwrap_or(0);
                fail(format!("Плеер не смог проиграть видео (код {code})"));
                let _ = e.eng.Shutdown();
                cur = None;
                continue;
            }
            if e.vw == 0 && !e.ev.meta.load(Relaxed) && e.eng.GetReadyState() < 1 {
                let waited = e.opened.elapsed().as_millis();
                if waited > 1500 && !e.kicked {
                    e.kicked = true;
                    crate::trace(&format!("player: долго грузится (сеть {}), Load()", e.eng.GetNetworkState()));
                    let _ = e.eng.Load();
                }
                if waited > 10000 {
                    let code = e.eng.GetError().ok().map(|er| er.GetErrorCode()).unwrap_or(0);
                    fail(format!("Плеер не открыл видео за 10 с (код {code})"));
                    let _ = e.eng.Shutdown();
                    cur = None;
                }
                continue;
            }
            if e.vw == 0 {
                let (mut w, mut h) = (0u32, 0u32);
                let _ = e.eng.GetNativeVideoSize(Some(&mut w), Some(&mut h));
                e.vw = w.max(2);
                e.vh = h.max(2);
                want_frame = true;
                READY.store(true, Relaxed);
                crate::trace(&format!("player: открыто {w}x{h}"));
                post();
            }
            if e.vw == 0 {
                continue;
            }
            let fresh = e.new_frame();
            let force = want_frame && !PLAYING.load(Relaxed);
            if let Some(pts) = fresh.filter(|p| *p != e.last_pts).or(if force { Some(e.last_pts) } else { None }) {
                match e.grab(bw, bh) {
                    Ok(img) => {
                        if e.last_pts < 0 {
                            crate::trace(&format!("player: первый кадр {}x{}", img.w, img.h));
                        }
                        e.last_pts = pts;
                        want_frame = false;
                        tries = 0;
                        if let Ok(mut g) = FRAME.lock() {
                            *g = Some(img);
                        }
                        READY.store(true, Relaxed);
                        FRAMES.store(true, Relaxed);
                        post();
                    }
                    Err(er) if force => {
                        tries += 1;
                        if tries > 60 {
                            crate::trace(&format!("player: кадр на паузе не дался: {}", er.message()));
                            want_frame = false;
                            tries = 0;
                        }
                    }
                    Err(_) => {}
                }
            }
            if PLAYING.load(Relaxed) {
                let now = e.eng.GetCurrentTime();
                POS.store((now * TICKS) as i64, Relaxed);
                if e.ev.ended.load(Relaxed) || e.eng.IsEnded().as_bool() {
                    crate::trace(&format!("player: дошло до конца ({now:.2} с)"));
                    PLAYING.store(false, Relaxed);
                    post();
                } else if last_post.elapsed().as_millis() >= 100 {
                    // время и шкала двигаются, даже если кадр не сменился
                    last_post = std::time::Instant::now();
                    post();
                }
            }
        }
    }
}
