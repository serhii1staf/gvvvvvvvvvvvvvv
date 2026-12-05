//! «Где работает»: клики и зум срабатывают только в выбранной программе
//! и (по желанию) только когда системный курсор скрыт — то есть в игре, когда целишься,
//! а не в меню / инвентаре / обычных окнах.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::Mutex;

use windows_sys::Win32::Foundation::{CloseHandle, HWND, POINT};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetClassNameW, GetCursorInfo, GetForegroundWindow, GetWindowThreadProcessId,
    WindowFromPoint, CURSORINFO, CURSOR_SHOWING, GA_ROOT,
};

/// Только в выбранной программе.
pub static ONLY_TARGET: AtomicBool = AtomicBool::new(false);
/// Не срабатывать, когда виден курсор мыши.
pub static HIDDEN_CURSOR_ONLY: AtomicBool = AtomicBool::new(false);
/// Имя exe выбранной программы (например "cs2.exe") или "class:Имя класса окна".
pub static TARGET: Mutex<String> = Mutex::new(String::new());
static TARGET_VER: AtomicU32 = AtomicU32::new(1);

pub fn set_target(name: &str) {
    if let Ok(mut t) = TARGET.lock() {
        *t = name.to_string();
    }
    TARGET_VER.fetch_add(1, Relaxed);
}

pub fn target() -> String {
    TARGET.lock().map(|t| t.clone()).unwrap_or_default()
}

/// Человеку: "cs2.exe" / "окно «UnityWndClass»".
pub fn target_label() -> String {
    let t = target();
    if t.is_empty() {
        "не выбрана".into()
    } else if let Some(c) = t.strip_prefix("class:") {
        format!("окно «{c}»")
    } else {
        t
    }
}

fn exe_name(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len);
        CloseHandle(h);
        if ok == 0 || len == 0 {
            return None;
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        path.rsplit(['\\', '/']).next().map(|s| s.to_string())
    }
}

fn class_name(hwnd: HWND) -> String {
    unsafe {
        let mut buf = [0u16; 256];
        let n = GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        String::from_utf16_lossy(&buf[..n.max(0) as usize])
    }
}

/// Идентификатор программы окна: имя exe, а если его не отдают (античит) — класс окна.
fn ident(hwnd: HWND) -> (u32, String) {
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        let id = exe_name(pid).unwrap_or_else(|| format!("class:{}", class_name(hwnd)));
        (pid, id)
    }
}

/// exe активного окна (для поиска запущенной игры).
pub fn foreground_ident() -> String {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_null() {
            return String::new();
        }
        ident(fg).1
    }
}

/// Программа под точкой экрана (для «кликни по окну игры»). None — если это наше окно.
pub fn ident_at(x: i32, y: i32) -> Option<String> {
    unsafe {
        let w = WindowFromPoint(POINT { x, y });
        if w.is_null() {
            return None;
        }
        let root = GetAncestor(w, GA_ROOT);
        let root = if root.is_null() { w } else { root };
        let (pid, id) = ident(root);
        if pid == GetCurrentProcessId() {
            None
        } else {
            Some(id)
        }
    }
}

struct Cache {
    hwnd: isize,
    ver: u32,
    ours: bool,
    matches: bool,
    name: String,
}

thread_local! {
    static CACHE: RefCell<Cache> = const { RefCell::new(Cache { hwnd: -1, ver: 0, ours: false, matches: false, name: String::new() }) };
}

pub fn cursor_visible() -> bool {
    unsafe {
        let mut ci: CURSORINFO = std::mem::zeroed();
        ci.cbSize = std::mem::size_of::<CURSORINFO>() as u32;
        // многие игры «прячут» курсор, ставя пустой (hCursor = NULL), а флаг SHOWING оставляют
        GetCursorInfo(&mut ci) != 0 && (ci.flags & CURSOR_SHOWING) != 0 && !ci.hCursor.is_null()
    }
}

/// Почему нельзя кликать прямо сейчас.
#[derive(Clone, PartialEq, Eq)]
pub enum Why {
    Ok,
    /// активно окно самого автокликера
    Ours,
    /// активна другая программа, а выбрана игра
    Other(String),
    /// виден курсор мыши (меню / инвентарь)
    Cursor,
}

/// Подробная проверка. Дёшево: тяжёлая часть кэшируется по активному окну.
pub fn check() -> Why {
    let fg = unsafe { GetForegroundWindow() };
    let ver = TARGET_VER.load(Relaxed);
    let only = ONLY_TARGET.load(Relaxed);
    let (ours, matches, name) = CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if c.hwnd != fg as isize || c.ver != ver {
            c.hwnd = fg as isize;
            c.ver = ver;
            if fg.is_null() {
                c.ours = false;
                c.matches = false;
                c.name = String::new();
            } else {
                let (pid, id) = ident(fg);
                c.ours = pid == unsafe { GetCurrentProcessId() };
                let t = target();
                c.matches = !t.is_empty() && id.eq_ignore_ascii_case(&t);
                c.name = id;
            }
        }
        (c.ours, c.matches, if only && !c.matches { c.name.clone() } else { String::new() })
    });
    if ours {
        return Why::Ours; // в окне самого автокликера — никогда
    }
    if only && !matches {
        return Why::Other(name);
    }
    if HIDDEN_CURSOR_ONLY.load(Relaxed) && cursor_visible() {
        return Why::Cursor;
    }
    Why::Ok
}

pub fn allowed() -> bool {
    check() == Why::Ok
}

/// Для выбора окна игры кликом: 0 — обычная программа, 1 — наше окно, 2 — панель задач / рабочий стол.
pub fn pick_kind(x: i32, y: i32) -> u8 {
    unsafe {
        let w = WindowFromPoint(POINT { x, y });
        if w.is_null() {
            return 2;
        }
        let root = GetAncestor(w, GA_ROOT);
        let root = if root.is_null() { w } else { root };
        let mut pid = 0u32;
        GetWindowThreadProcessId(root, &mut pid);
        if pid == GetCurrentProcessId() {
            return 1;
        }
        match class_name(root).as_str() {
            "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "Progman" | "WorkerW" | "NotifyIconOverflowWindow"
            | "TopLevelWindowForOverflowXamlIsland" | "XamlExplorerHostIslandWindow" | "Windows.UI.Core.CoreWindow" => 2,
            _ => 0,
        }
    }
}
