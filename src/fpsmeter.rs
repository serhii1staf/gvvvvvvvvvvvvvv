//! Замер FPS игры: сколько раз в секунду окно игры показывает НОВЫЙ кадр. Тот же захват Windows,
//! что у записи, но кадры никуда не копируются — только считаются (нагрузка почти нулевая).
//! Выше частоты экрана (60/144 Гц) не покажет: больше кадров экран и не выводит.

use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use windows_capture::capture::{CaptureControl, Context, GraphicsCaptureApiHandler};
use windows_capture::frame::Frame;
use windows_capture::graphics_capture_api::InternalCaptureControl;
use windows_capture::settings::{
    ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings, MinimumUpdateIntervalSettings,
    SecondaryWindowSettings, Settings,
};
use windows_capture::window::Window;

/// [0] — замер по кнопке, [1] — сторож просадок (свои счётчики, не мешают друг другу)
static FRAMES: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];

struct Counter {
    idx: usize,
}

impl GraphicsCaptureApiHandler for Counter {
    type Flags = usize;
    type Error = String;

    fn new(ctx: Context<Self::Flags>) -> Result<Self, Self::Error> {
        Ok(Counter { idx: ctx.flags.min(1) })
    }

    fn on_frame_arrived(&mut self, _frame: &mut Frame, _control: InternalCaptureControl) -> Result<(), Self::Error> {
        FRAMES[self.idx].fetch_add(1, Relaxed);
        Ok(())
    }

    fn on_closed(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }
}

pub struct Meter {
    control: Option<CaptureControl<Counter, String>>,
}

/// Сколько кадров насчитано с запуска программы (разница между двумя замерами — кадры за отрезок).
pub fn frames() -> u64 {
    FRAMES[0].load(Relaxed)
}

/// Кадры, насчитанные сторожем просадок.
pub fn frames_watch() -> u64 {
    FRAMES[1].load(Relaxed)
}

/// Начать считать кадры окна `hwnd`.
pub fn start(hwnd: isize) -> Result<Meter, String> {
    start_idx(hwnd, 0)
}

/// То же для сторожа просадок (свой счётчик).
pub fn start_watch(hwnd: isize) -> Result<Meter, String> {
    start_idx(hwnd, 1)
}

fn start_idx(hwnd: isize, idx: usize) -> Result<Meter, String> {
    let mut last = String::new();
    for border in [DrawBorderSettings::WithoutBorder, DrawBorderSettings::Default] {
        let settings = Settings::new(
            Window::from_raw_hwnd(hwnd as *mut c_void),
            CursorCaptureSettings::WithoutCursor,
            border,
            SecondaryWindowSettings::Default,
            MinimumUpdateIntervalSettings::Default,
            DirtyRegionSettings::Default,
            ColorFormat::Bgra8,
            idx,
        );
        match Counter::start_free_threaded(settings) {
            Ok(c) => return Ok(Meter { control: Some(c) }),
            Err(e) => last = e.to_string(),
        }
    }
    Err(format!("Windows не дала посчитать кадры игры ({last})"))
}

impl Meter {
    pub fn stop(mut self) {
        if let Some(c) = self.control.take() {
            let _ = c.stop();
        }
    }
}

impl Drop for Meter {
    fn drop(&mut self) {
        if let Some(c) = self.control.take() {
            let _ = c.stop();
        }
    }
}
