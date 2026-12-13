//! Поток кликера: следит за горячей клавишей / зажатой ЛКМ и шлёт клики через SendInput.
//! С окном общается только через атомики и PostMessage — без блокировок.
//!
//! Режим «Держу ЛКМ»: программа сама кликает левой кнопкой, поэтому GetAsyncKeyState
//! не может отличить «пользователь держит» от «мы только что нажали/отпустили».
//! Поэтому настоящее состояние кнопок берём из глобального хука мыши (WH_MOUSE_LL),
//! пропуская события с нашей меткой MAGIC.

use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU32, AtomicU64, AtomicU8, Ordering::*};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST, THREAD_PRIORITY_TIME_CRITICAL,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_MOUSE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
    MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, PostMessageW, SetWindowsHookExW, HC_ACTION, MSG, MSLLHOOKSTRUCT,
    WH_MOUSE_LL, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_RBUTTONDOWN, WM_RBUTTONUP,
};

/// Пауза «кнопка отпущена» в игровом режиме: от 1 кадра (60 FPS = 16,7 мс) с запасом.
pub(crate) const GAME_GAP_MIN_MS: u64 = 20;
pub(crate) const GAME_GAP_MAX_MS: u64 = 40;
/// «Турбо»: пауза 8 мс — до ~60 кликов в секунду. Игра с FPS 120+ видит каждый клик,
/// при 60 FPS часть кликов может склеиться (это предел самой игры, не автокликера).
pub(crate) const TURBO_GAP_MS: u64 = 8;

/// Метка наших собственных кликов (dwExtraInfo). Окно и хук игнорируют такие события.
pub const MAGIC: usize = 0x4143_4C4B; // "ACLK"

/// Сообщение окну: состояние поменялось (вкл/выкл, начал/перестал кликать).
pub const WM_APP_STATE: u32 = 0x8000 + 1;
/// Сообщение окну: настоящая ПКМ нажата / отпущена (для зума).
pub const WM_APP_RMB: u32 = 0x8000 + 2;
/// Сообщение окну: пользователь кликнул по окну, которое выбирает «программой для работы».
pub const WM_APP_PICKED: u32 = 0x8000 + 3;
/// Сообщение окну: колесо переключило оружие — обнови круг слева внизу.
pub const WM_APP_WEAPONS: u32 = 0x8000 + 25;

pub const TRIGGER_LMB: u8 = 0; // включено + зажата ЛКМ -> кликает
pub const TRIGGER_TOGGLE: u8 = 1; // клавиша: нажал — кликает, ещё раз — стоп
pub const TRIGGER_HOLD: u8 = 2; // кликает, пока зажата клавиша

pub const ACTION_CLICK: u8 = 0;
pub const ACTION_HOLD: u8 = 1;

pub struct Shared {
    /// Главный переключатель (СТАРТ/СТОП, горячая клавиша).
    pub running: AtomicBool,
    /// Прямо сейчас шлём клики.
    pub clicking: AtomicBool,
    pub interval_ms: AtomicU32,
    pub hotkey: AtomicU32,
    pub trigger: AtomicU8,
    pub button: AtomicU8, // 0 левая, 1 правая, 2 средняя
    pub action: AtomicU8,
    pub capturing: AtomicBool,
    pub clicks: AtomicU64,
    pub started_ms: AtomicU64,
    pub hwnd: AtomicIsize,
    pub quit: AtomicBool,
    /// Настоящая (физическая) ЛКМ зажата — по данным хука.
    pub phys_lmb: AtomicBool,
    /// Счётчик настоящих нажатий ЛКМ.
    pub lmb_presses: AtomicU64,
    pub hook_ok: AtomicBool,
    /// Настоящая (физическая) ПКМ зажата.
    pub phys_rmb: AtomicBool,
    /// «Игровые клики»: кнопка отпущена/нажата хотя бы ~1 кадр, чтобы игра (Roblox и др.) заметила клик.
    pub game_clicks: AtomicBool,
    /// Текущее нажатие ЛКМ перехвачено (до игры не дошло) — кликаем сами полноценными кликами.
    pub lmb_swallowed: AtomicBool,
    /// Ждём клик по окну игры (вкладка «Где работает»).
    pub picking: AtomicBool,
    pub pick_x: AtomicI32,
    pub pick_y: AtomicI32,
    /// Турбо для игровых кликов (пауза 8 мс вместо 20).
    pub turbo: AtomicBool,
}

// ---------------- AFK: задержка старта и «экран не гаснет» ----------------
/// Во сколько (клик-времени) можно начинать кликать. 0 — без задержки.
static ARM_DEADLINE_MS: AtomicU64 = AtomicU64::new(0);

/// AFK: через сколько секунд начинать (после F6). 0 — сразу.
pub fn arm(delay_secs: u32) {
    ARM_DEADLINE_MS.store(if delay_secs > 0 { now_ms() + delay_secs as u64 * 1000 } else { 0 }, Relaxed);
}
/// Сколько осталось до первого клика (мс). 0 — можно.
pub fn wait_left_ms() -> u64 {
    ARM_DEADLINE_MS.load(Relaxed).saturating_sub(now_ms())
}
/// Выключились (или ушли со страницы): сбросить паузу и отпустить экран.
pub fn disarm() {
    ARM_DEADLINE_MS.store(0, Relaxed);
    keep_awake(false);
}
/// «Экран не гаснет»: Windows не засыпает и не гасит экран, пока включено.
pub fn keep_awake(on: bool) -> bool {
    use windows_sys::Win32::System::Power::{SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED};
    let st = if on { ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED } else { ES_CONTINUOUS };
    let got = unsafe { SetThreadExecutionState(st) };
    got != 0
}
/// Включить таймер сна заново (на выходе из программы).
pub fn keep_awake_off() {
    keep_awake(false);
}
/// Гейт в потоке кликера: до срабатывания таймера клики не идут.
fn afk_gate_open() -> bool {
    let d = ARM_DEADLINE_MS.load(Relaxed);
    d == 0 || now_ms() >= d
}

pub static SHARED: Shared = Shared {
    running: AtomicBool::new(false),
    clicking: AtomicBool::new(false),
    interval_ms: AtomicU32::new(50),
    hotkey: AtomicU32::new(0x75), // F6
    trigger: AtomicU8::new(TRIGGER_LMB),
    button: AtomicU8::new(0),
    action: AtomicU8::new(ACTION_CLICK),
    capturing: AtomicBool::new(false),
    clicks: AtomicU64::new(0),
    started_ms: AtomicU64::new(0),
    hwnd: AtomicIsize::new(0),
    quit: AtomicBool::new(false),
    phys_lmb: AtomicBool::new(false),
    lmb_presses: AtomicU64::new(0),
    hook_ok: AtomicBool::new(false),
    phys_rmb: AtomicBool::new(false),
    game_clicks: AtomicBool::new(true),
    lmb_swallowed: AtomicBool::new(false),
    picking: AtomicBool::new(false),
    pick_x: AtomicI32::new(0),
    pick_y: AtomicI32::new(0),
    turbo: AtomicBool::new(false),
};

static SWALLOW_UP: AtomicBool = AtomicBool::new(false);
/// «Отпускание» ЛКМ, которое надо съесть, потому что съели и «нажатие».
static SWALLOW_LMB_UP: AtomicBool = AtomicBool::new(false);

/// Перехватывать ли настоящее нажатие ЛКМ: включено, режим «Держу ЛКМ», игровые клики, и мы в игре.
/// Тогда игра видит ТОЛЬКО наши чистые клики «нажал-отпустил». Иначе (если настоящая кнопка
/// остаётся зажатой) игры, которые следят за самим устройством мыши (Roblox), считают кнопку
/// зажатой всё время и наших «отпусканий» не замечают — клики не засчитываются.
fn should_swallow_lmb() -> bool {
    SHARED.running.load(Relaxed)
        && SHARED.trigger.load(Relaxed) == TRIGGER_LMB
        && SHARED.button.load(Relaxed) == 0
        && SHARED.game_clicks.load(Relaxed)
        && !SHARED.capturing.load(Relaxed)
        && crate::filter::allowed()
}

/// Колесо переключило оружие — сказать окну, что надо обновить круг.
pub fn post_weapons() {
    post(WM_APP_WEAPONS, 0);
}

fn post(msg: u32, wp: usize) {
    let h = SHARED.hwnd.load(Relaxed);
    if h != 0 {
        unsafe {
            PostMessageW(h as _, msg, wp, 0);
        }
    }
}

static EPOCH: OnceLock<Instant> = OnceLock::new();

pub fn now_ms() -> u64 {
    EPOCH.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// «Глушилка» опроса клавиатуры: пока включена, hotkey считается НЕнажатым.
/// Нужна, когда мы сами шлём в игру Shift+F6 (переключение интерфейса Roblox) —
/// иначе приложение увидело бы свой F6 и переключило кликер посреди игры.
static HOTKEY_MUTE: AtomicBool = AtomicBool::new(false);

pub fn hotkey_mute(on: bool) {
    HOTKEY_MUTE.store(on, Relaxed);
}

/// Опрос «нажата ли клавиша» с учётом глушения (используется и для горячей клавиши, и для F10).
fn key_down_muted(vk: u32) -> bool {
    !HOTKEY_MUTE.load(Relaxed) && key_down(vk)
}

pub fn key_down(vk: u32) -> bool {
    unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 }
}

// ---------------- хук мыши ----------------

unsafe extern "system" fn mouse_hook(code: i32, wp: usize, lp: isize) -> isize {
    if code == HC_ACTION as i32 && lp != 0 {
        let ms = &*(lp as *const MSLLHOOKSTRUCT);
        if ms.dwExtraInfo != MAGIC {
            // «Запись мыши»: нажатия кнопок и их позиции (клики по самому автокликеру не пишем)
            if crate::macrorec::recording() {
                if wp as u32 == WM_MOUSEMOVE {
                    // движение — лёгкая вещь, без pick_kind: путь поверх нашего окна безвреден
                    crate::macrorec::record_move(ms.pt.x, ms.pt.y);
                }
            }
            if crate::macrorec::recording() {
                let btn = match wp as u32 {
                    WM_LBUTTONDOWN => Some(0u8),
                    WM_RBUTTONDOWN => Some(1u8),
                    WM_MBUTTONDOWN => Some(2u8),
                    _ => None,
                };
                if let Some(b) = btn {
                    if crate::filter::pick_kind(ms.pt.x, ms.pt.y) != 1 {
                        crate::macrorec::record_click(ms.pt.x, ms.pt.y, b);
                    }
                }
            }
            match wp as u32 {
                WM_LBUTTONDOWN => {
                    // выбор окна игры. Клики по панели задач / рабочему столу (переключение на игру)
                    // и по самому автокликеру пропускаем как обычно — ждём клик именно по игре.
                    if SHARED.picking.load(Relaxed) && crate::filter::pick_kind(ms.pt.x, ms.pt.y) == 0 {
                        SHARED.picking.store(false, Relaxed);
                        // запоминаем точку, сам клик «съедаем» (чтобы не выстрелить)
                        SHARED.pick_x.store(ms.pt.x, Relaxed);
                        SHARED.pick_y.store(ms.pt.y, Relaxed);
                        SWALLOW_UP.store(true, Relaxed);
                        post(WM_APP_PICKED, 0);
                        return 1;
                    }
                    crate::rec::mark(crate::rec::MARK_SHOT);
                    let swallow = should_swallow_lmb();
                    SHARED.lmb_swallowed.store(swallow, Relaxed);
                    SHARED.phys_lmb.store(true, Relaxed);
                    SHARED.lmb_presses.fetch_add(1, Relaxed);
                    if swallow {
                        SWALLOW_LMB_UP.store(true, Relaxed);
                        return 1;
                    }
                }
                WM_LBUTTONUP => {
                    if SWALLOW_UP.swap(false, Relaxed) {
                        return 1;
                    }
                    SHARED.phys_lmb.store(false, Relaxed);
                    if SWALLOW_LMB_UP.swap(false, Relaxed) {
                        return 1;
                    }
                }
                WM_RBUTTONDOWN => {
                    crate::rec::mark(crate::rec::MARK_AIM);
                    SHARED.phys_rmb.store(true, Relaxed);
                    post(WM_APP_RMB, 1);
                }
                WM_RBUTTONUP => {
                    SHARED.phys_rmb.store(false, Relaxed);
                    post(WM_APP_RMB, 0);
                }
                WM_MOUSEWHEEL => {
                    // «Оружие»: колесо переключает ячейку (в игру уходит цифра 1..9)
                    let delta = ((ms.mouseData >> 16) & 0xFFFF) as u16 as i16 as i32;
                    if crate::weapons::on_wheel(delta) {
                        return 1;
                    }
                }
                _ => {}
            }
        }
    }
    CallNextHookEx(null_mut(), code, wp, lp)
}

/// Отдельный поток с хуком и своим циклом сообщений (хуку нужен быстрый отклик).
pub fn spawn_hook() {
    let _ = std::thread::Builder::new().name("mouse-hook".into()).spawn(|| unsafe {
        // хук стоит на пути КАЖДОГО движения мыши — он должен отвечать мгновенно, даже когда игра грузит CPU
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        let h = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), GetModuleHandleW(null_mut()), 0);
        SHARED.hook_ok.store(!h.is_null(), Relaxed);
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {}
    });
}

/// Настоящая ЛКМ зажата? Если хук не встал — запасной вариант через GetAsyncKeyState.
fn lmb_physically_down() -> bool {
    if SHARED.hook_ok.load(Relaxed) {
        SHARED.phys_lmb.load(Relaxed)
    } else {
        key_down(0x01)
    }
}

// ---------------- ввод ----------------

fn flags_for(button: u8) -> (u32, u32) {
    match button {
        1 => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
        2 => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
        _ => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
    }
}

fn mouse(flags: u32) -> INPUT {
    unsafe {
        let mut i: INPUT = std::mem::zeroed();
        i.r#type = INPUT_MOUSE;
        i.Anonymous.mi.dwFlags = flags;
        i.Anonymous.mi.dwExtraInfo = MAGIC;
        i
    }
}

fn send(inputs: &[INPUT]) {
    unsafe {
        SendInput(inputs.len() as u32, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32);
    }
}

/// Обычный клик: нажать + отпустить.
pub(crate) fn click(button: u8) {
    let (d, u) = flags_for(button);
    send(&[mouse(d), mouse(u)]);
}

/// Клик, пока пользователь сам держит эту же кнопку: отпустить + снова нажать.
/// Так каждый цикл даёт полноценный клик, а кнопка остаётся «зажатой», как у пользователя.
fn reclick(button: u8) {
    let (d, u) = flags_for(button);
    send(&[mouse(u), mouse(d)]);
}

/// Сдвиг мыши на dx пикселей (туда и сразу обратно — на глаз не видно, прицел не сбивается).
pub(crate) fn nudge(dx: i32) {
    let mut i = mouse(MOUSEEVENTF_MOVE);
    unsafe {
        i.Anonymous.mi.dx = dx;
    }
    send(&[i]);
}

pub(crate) fn press(button: u8, down: bool) {
    let (d, u) = flags_for(button);
    send(&[mouse(if down { d } else { u })]);
}

pub(crate) fn notify() {
    post(WM_APP_STATE, 0);
}

/// Точность системного таймера 15.6 мс -> 1 мс.
pub fn enable_fast_timer() {
    unsafe {
        windows_sys::Win32::Media::timeBeginPeriod(1);
    }
}

pub fn spawn() -> std::thread::JoinHandle<()> {
    std::thread::Builder::new()
        .name("clicker".into())
        .spawn(worker)
        .expect("thread")
}

fn worker() {
    unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
    }
    let mut was_running = false;
    let mut was_clicking = false;
    let mut clicking_mode = TRIGGER_TOGGLE; // в каком режиме шла текущая серия
    let mut key_was = true; // не реагируем на клавишу, зажатую в момент запуска
    let mut wait_release = true; // после назначения клавиши ждём, пока её отпустят
    let mut held: Option<u8> = None; // какая кнопка мыши сейчас зажата нами
    let mut arm_presses = 0u64; // счётчик нажатий ЛКМ в момент включения
    let mut next = Instant::now();
    let mut f10_was = false; // для F10 (макрос) — фронт нажатия
    let mut play_idx = 0usize; // макрос: какой клик сейчас
    let mut play_next = Instant::now(); // макрос: когда следующий
    let mut was_playing = false; // макрос: было ли включено

    loop {
        if SHARED.quit.load(Relaxed) {
            break;
        }
        let trigger = SHARED.trigger.load(Relaxed);

        // ---------- горячая клавиша ----------
        if SHARED.capturing.load(Relaxed) {
            wait_release = true;
        } else {
            let vk = SHARED.hotkey.load(Relaxed);
            let down = key_down_muted(vk);
            if wait_release {
                if !down {
                    wait_release = false;
                }
            } else if trigger == TRIGGER_HOLD {
                if down != SHARED.running.load(Relaxed) {
                    SHARED.running.store(down, Relaxed);
                }
            } else if down && !key_was {
                SHARED.running.fetch_xor(true, Relaxed);
            }
            key_was = down;
        }

        // ---------- макрос: F10 переключает проигрывание по кругу (F6 — общий стоп, через WM_APP_STATE) ----------
        if !SHARED.capturing.load(Relaxed) {
            let f10 = key_down_muted(crate::macrorec::MAC_KEY);
            if f10 != f10_was {
                f10_was = f10;
                if f10 {
                    crate::macrorec::toggle_play();
                    notify();
                }
            }
        } else {
            f10_was = key_down_muted(crate::macrorec::MAC_KEY);
        }
        if crate::macrorec::playing() {
            if !was_playing {
                was_playing = true;
                play_idx = 0;
                play_next = Instant::now() + Duration::from_millis(120);
            }
            let n = crate::macrorec::count();
            if n == 0 {
                crate::macrorec::stop_play();
                notify();
            } else if Instant::now() >= play_next {
                if let Some(ev) = crate::macrorec::event(play_idx) {
                    crate::macrorec::fire(&ev);
                }
                play_idx += 1;
                if play_idx >= n {
                    play_idx = 0;
                    play_next = Instant::now() + Duration::from_millis(crate::macrorec::LOOP_GAP_MS);
                } else if let Some(ev) = crate::macrorec::event(play_idx) {
                    // точка пути — не дольше 40 мс за шаг, клики ждут свой паузы как записано
                    let cap = if ev.kind == 3 { 40 } else { 30_000 };
                    play_next = Instant::now() + Duration::from_millis(ev.dt.min(cap));
                } else {
                    play_next = Instant::now() + Duration::from_millis(16);
                }
            }
        } else {
            was_playing = false;
        }

        // ---------- вкл / выкл ----------
        let running = SHARED.running.load(Relaxed);
        if running != was_running {
            was_running = running;
            // в режиме ЛКМ кликаем только после НОВОГО нажатия (не от клика по кнопке «Включить»)
            arm_presses = SHARED.lmb_presses.load(Relaxed);
            notify();
        }

        // ---------- кликаем ли прямо сейчас ----------
        // макрос — отдельная штука: пока он играет, автокликер (AFK) не мешает — мы его пропускаем
        let macro_playing = crate::macrorec::playing();
        let button = SHARED.button.load(Relaxed);
        let clicking = running
            && crate::filter::allowed()
            && afk_gate_open()
            && !macro_playing
            && match trigger {
                TRIGGER_LMB => {
                    lmb_physically_down()
                        && (SHARED.lmb_presses.load(Relaxed) != arm_presses || !SHARED.hook_ok.load(Relaxed))
                }
                _ => true,
            };
        if clicking != was_clicking {
            was_clicking = clicking;
            if clicking {
                clicking_mode = trigger;
                SHARED.clicks.store(0, Relaxed);
                SHARED.started_ms.store(now_ms(), Relaxed);
                // в режиме ЛКМ первое нажатие уже сделал сам пользователь
                // (если только мы его не перехватили — тогда первый клик сразу)
                let first = if trigger == TRIGGER_LMB && !SHARED.lmb_swallowed.load(Relaxed) {
                    Duration::from_millis(SHARED.interval_ms.load(Relaxed).max(1) as u64)
                } else {
                    Duration::ZERO
                };
                next = Instant::now() + first;
            } else if clicking_mode == TRIGGER_LMB && button == 0 {
                // Страховка: если пользователь отпустил ЛКМ ровно между нашими «отпустить/нажать»,
                // кнопка могла остаться нажатой. Лишнее «отпустить» безвредно.
                press(0, false);
            }
            SHARED.clicking.store(clicking, Relaxed);
            notify();
        }

        // ---------- удержание кнопки мыши (не для режима ЛКМ) ----------
        let want_hold = clicking && trigger != TRIGGER_LMB && SHARED.action.load(Relaxed) == ACTION_HOLD;
        match (held, want_hold) {
            (Some(b), false) => {
                press(b, false);
                held = None;
            }
            (Some(b), true) if b != button => {
                press(b, false);
                press(button, true);
                held = Some(button);
            }
            (None, true) => {
                press(button, true);
                held = Some(button);
            }
            _ => {}
        }

        // ---------- клики ----------
        if clicking && !want_hold {
            let now = Instant::now();
            if now >= next {
                let interval_ms = SHARED.interval_ms.load(Relaxed).max(1) as u64;
                // Игры (Roblox, Unity, Unreal…) смотрят на кнопку раз в кадр (~16 мс при 60 FPS).
                // Если «отпустить» и «нажать» прилетают в один момент, игра клика не видит —
                // поэтому в игровом режиме между ними пауза минимум в кадр с запасом.
                let gap = if SHARED.game_clicks.load(Relaxed) {
                    let min = if SHARED.turbo.load(Relaxed) { TURBO_GAP_MS } else { GAME_GAP_MIN_MS };
                    Duration::from_millis((interval_ms / 2).clamp(min, GAME_GAP_MAX_MS))
                } else {
                    Duration::ZERO
                };
                // настоящая ЛКМ перехвачена — кнопка для системы отпущена, делаем полные клики
                let lmb_mode = trigger == TRIGGER_LMB && button == 0 && !SHARED.lmb_swallowed.load(Relaxed);
                if gap.is_zero() {
                    if lmb_mode {
                        reclick(0);
                    } else {
                        click(button);
                    }
                } else if lmb_mode {
                    press(0, false); // отпустить (пользователь держит ЛКМ сам)
                    std::thread::sleep(gap);
                    // если пользователь за это время отпустил ЛКМ — обратно не зажимаем
                    if lmb_physically_down() && SHARED.running.load(Relaxed) {
                        nudge(1); // Roblox засчитывает клик по кнопкам интерфейса только после движения мыши
                        press(0, true);
                        nudge(-1);
                    }
                } else {
                    nudge(1);
                    press(button, true);
                    nudge(-1);
                    std::thread::sleep(gap);
                    press(button, false);
                }
                SHARED.clicks.fetch_add(1, Relaxed);
                let after = Instant::now();
                next += Duration::from_millis(interval_ms);
                // кнопка должна побыть и в другом состоянии не меньше паузы; долг не копим
                if next < after + gap {
                    next = after + gap;
                }
            }
            // ждём следующий клик: только спим (таймер Windows 1 мс), процессор не крутим —
            // иначе поток с высоким приоритетом отнимал бы ядро у игры и всё лагало
            let left = next.saturating_duration_since(Instant::now());
            if left > Duration::from_millis(5) {
                std::thread::sleep(Duration::from_millis(4));
            } else if !left.is_zero() {
                std::thread::sleep(left.max(Duration::from_micros(500)));
            }
        } else {
            std::thread::sleep(Duration::from_millis(3));
        }
    }

    if let Some(b) = held {
        press(b, false);
    }
}
