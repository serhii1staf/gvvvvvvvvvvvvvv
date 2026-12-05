//! Вкладка «FPS»: ускорение ПК, пока идёт игра, и перезапуск Roblox.
//! Только обычные средства Windows (как в Диспетчере задач): приоритет процессов и схема питания.
//! В память игры ничего не пишем и не читаем — это не чит.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use windows_sys::core::GUID;
use windows_sys::Wdk::System::Threading::{NtQueryInformationProcess, ProcessCommandLineInformation};
use windows_sys::Win32::Foundation::{CloseHandle, LocalFree, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Power::{PowerGetActiveScheme, PowerSetActiveScheme};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetPriorityClass, OpenProcess, SetPriorityClass, TerminateProcess, WaitForSingleObject,
    ABOVE_NORMAL_PRIORITY_CLASS, BELOW_NORMAL_PRIORITY_CLASS, HIGH_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use crate::gfx::wide;

/// Фоновые программы, которые съедают процессор, пока играешь. Их только «притормаживаем»
/// (пониженный приоритет), ничего не закрываем. Голосовые чаты (Discord) не трогаем.
const HEAVY: &[&str] = &[
    "chrome.exe",
    "msedge.exe",
    "firefox.exe",
    "opera.exe",
    "opera_gx.exe",
    "brave.exe",
    "vivaldi.exe",
    "browser.exe", // Яндекс Браузер
    "msedgewebview2.exe",
    "steam.exe",
    "steamwebhelper.exe",
    "epicgameslauncher.exe",
    "epicwebhelper.exe",
    "eadesktop.exe",
    "battle.net.exe",
    "onedrive.exe",
    "dropbox.exe",
    "googledrivefs.exe",
    "teams.exe",
    "ms-teams.exe",
    "telegram.exe",
    "whatsapp.exe",
    "slack.exe",
    "skype.exe",
    "zoom.exe",
    "widgets.exe",
    "phoneexperiencehost.exe",
    "yourphone.exe",
    "searchapp.exe",
    "adobe desktop service.exe",
    "creative cloud.exe",
    "qbittorrent.exe",
    "utorrent.exe",
    "bittorrent.exe",
];

/// Схема питания «Высокая производительность» (есть во всех Windows).
const GUID_HIGH_PERF: GUID = GUID::from_u128(0x8c5e7fda_e8bf_4a96_9a85_a6e23a8c635c);

fn same(a: &GUID, b: &GUID) -> bool {
    a.data1 == b.data1 && a.data2 == b.data2 && a.data3 == b.data3 && a.data4 == b.data4
}

#[derive(Default)]
pub struct Boost {
    /// pid → прежний класс приоритета (чтобы вернуть ровно как было)
    lowered: HashMap<u32, u32>,
    /// pid игры, которой подняли приоритет, и её прежний класс
    game: Option<(u32, u32)>,
    /// схема питания до нас
    power_prev: Option<GUID>,
    pub power_failed: bool,
    own_raised: bool,
}

pub struct Want {
    pub prio: bool,
    pub background: bool,
    pub power: bool,
}

fn exe_name(e: &PROCESSENTRY32W) -> String {
    let n = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
    String::from_utf16_lossy(&e.szExeFile[..n]).to_lowercase()
}

/// Все процессы: (pid, имя exe в нижнем регистре).
pub fn processes() -> Vec<(u32, String)> {
    let mut v = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap.is_null() || snap == INVALID_HANDLE_VALUE {
            return v;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut e) != 0;
        while ok {
            v.push((e.th32ProcessID, exe_name(&e)));
            ok = Process32NextW(snap, &mut e) != 0;
        }
        CloseHandle(snap);
    }
    v
}

/// Поменять класс приоритета; вернуть прежний (None — Windows не дала).
fn set_class(pid: u32, class: u32, only_if: Option<u32>) -> Option<u32> {
    unsafe {
        let h = OpenProcess(PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let prev = GetPriorityClass(h);
        let mut res = None;
        if prev != 0 && only_if.map_or(true, |c| c == prev) {
            if prev == class || SetPriorityClass(h, class) != 0 {
                res = Some(prev);
            }
        }
        CloseHandle(h);
        res
    }
}

impl Boost {
    /// Раз в ~2 с. `game_pid` — pid запущенной игры, `game_fg` — игра сейчас на переднем плане.
    pub fn tick(&mut self, w: &Want, game_pid: Option<u32>, game_fg: bool) -> Vec<String> {
        // ---- приоритет игры (только пока в неё играют — чтобы в браузере не тормозило) ----
        let want_game = if w.prio && game_fg { game_pid } else { None };
        if self.game.map(|g| g.0) != want_game {
            self.restore_game();
            if let Some(pid) = want_game {
                if let Some(prev) = set_class(pid, HIGH_PRIORITY_CLASS, None) {
                    self.game = Some((pid, prev));
                }
            }
        }
        // свой процесс чуть выше обычного: перехват мыши не должен ждать игру → мышь не лагает
        let own = w.prio && game_pid.is_some();
        if own != self.own_raised {
            unsafe {
                SetPriorityClass(GetCurrentProcess(), if own { ABOVE_NORMAL_PRIORITY_CLASS } else { NORMAL_PRIORITY_CLASS });
            }
            self.own_raised = own;
        }

        // ---- фоновые программы ----
        let mut names = Vec::new();
        if w.background && game_fg && game_pid.is_some() {
            let procs = processes();
            // закрытые процессы забываем
            self.lowered.retain(|pid, _| procs.iter().any(|(p, _)| p == pid));
            for (pid, exe) in &procs {
                if !HEAVY.contains(&exe.as_str()) {
                    continue;
                }
                if !self.lowered.contains_key(pid) {
                    // трогаем только «обычные» — если пользователь сам что-то настроил, не мешаем
                    if let Some(prev) = set_class(*pid, BELOW_NORMAL_PRIORITY_CLASS, Some(NORMAL_PRIORITY_CLASS)) {
                        self.lowered.insert(*pid, prev);
                    }
                }
                if self.lowered.contains_key(pid) {
                    let nice = exe.trim_end_matches(".exe").to_string();
                    if !names.contains(&nice) {
                        names.push(nice);
                    }
                }
            }
        } else {
            self.restore_background();
        }

        // ---- питание: пока игра запущена (не дёргаем при каждом Alt+Tab) ----
        let want_power = w.power && game_pid.is_some();
        if want_power && self.power_prev.is_none() && !self.power_failed {
            unsafe {
                let mut cur: *mut GUID = std::ptr::null_mut();
                if PowerGetActiveScheme(std::ptr::null_mut(), &mut cur) == 0 && !cur.is_null() {
                    let prev = *cur;
                    LocalFree(cur as _);
                    if same(&prev, &GUID_HIGH_PERF) {
                        self.power_prev = Some(prev);
                    } else if PowerSetActiveScheme(std::ptr::null_mut(), &GUID_HIGH_PERF) == 0 {
                        self.power_prev = Some(prev);
                    } else {
                        self.power_failed = true;
                    }
                } else {
                    self.power_failed = true;
                }
            }
        } else if !want_power {
            self.restore_power();
            if game_pid.is_none() {
                self.power_failed = false;
            }
        }
        names
    }

    pub fn game_boosted(&self) -> bool {
        self.game.is_some()
    }
    pub fn power_on(&self) -> bool {
        self.power_prev.is_some()
    }

    fn restore_game(&mut self) {
        if let Some((pid, prev)) = self.game.take() {
            set_class(pid, prev, Some(HIGH_PRIORITY_CLASS));
        }
    }
    fn restore_background(&mut self) {
        for (pid, prev) in self.lowered.drain() {
            set_class(pid, prev, Some(BELOW_NORMAL_PRIORITY_CLASS));
        }
    }
    fn restore_power(&mut self) {
        if let Some(prev) = self.power_prev.take() {
            if !same(&prev, &GUID_HIGH_PERF) {
                unsafe {
                    PowerSetActiveScheme(std::ptr::null_mut(), &prev);
                }
            }
        }
    }

    /// Вернуть всё как было (выход из программы).
    pub fn restore_all(&mut self) {
        self.restore_game();
        self.restore_background();
        self.restore_power();
        if self.own_raised {
            unsafe {
                SetPriorityClass(GetCurrentProcess(), NORMAL_PRIORITY_CLASS);
            }
            self.own_raised = false;
        }
    }
}

// ---------------- перезапуск Roblox ----------------

const ROBLOX_EXES: [&str; 2] = ["robloxplayerbeta.exe", "windows10universal.exe"];

/// Командная строка процесса (Windows 8.1+, без чтения памяти процесса).
fn command_line(h: HANDLE) -> Option<String> {
    unsafe {
        let mut need = 0u32;
        NtQueryInformationProcess(h, ProcessCommandLineInformation, std::ptr::null_mut(), 0, &mut need);
        if need == 0 || need > 1 << 20 {
            return None;
        }
        let mut buf = vec![0u64; (need as usize + 7) / 8 + 1];
        let st = NtQueryInformationProcess(
            h,
            ProcessCommandLineInformation,
            buf.as_mut_ptr() as _,
            (buf.len() * 8) as u32,
            &mut need,
        );
        if st < 0 {
            return None;
        }
        // UNICODE_STRING { Length: u16, MaximumLength: u16, Buffer: *const u16 }
        let len = (buf[0] & 0xFFFF) as usize / 2;
        let ptr = buf[1] as usize as *const u16;
        if ptr.is_null() || len == 0 {
            return None;
        }
        Some(String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len)))
    }
}

/// placeId из командной строки Roblox (запуск с сайта: ...placeId=123... или ...placeId%3D123...).
fn place_id(cmd: &str) -> Option<u64> {
    let low = cmd.to_lowercase();
    for key in ["placeid%3d", "placeid="] {
        if let Some(i) = low.find(key) {
            let digits: String = low[i + key.len()..].chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(n) = digits.parse::<u64>() {
                if n > 0 {
                    return Some(n);
                }
            }
        }
    }
    None
}

fn shell_open(target: &str) -> bool {
    let op = wide("open");
    let t = wide(target);
    unsafe {
        let r = ShellExecuteW(std::ptr::null_mut(), op.as_ptr(), t.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL);
        r as usize > 32
    }
}

pub fn roblox_running() -> bool {
    processes().iter().any(|(_, e)| ROBLOX_EXES.contains(&e.as_str()))
}

/// Закрыть Roblox и запустить снова (в ту же игру, если удалось узнать её номер).
/// `rewrite` — записать настройки графики в промежутке. Работает в отдельном потоке.
/// Возвращает текст для пользователя.
pub fn restart_roblox(installed: Option<PathBuf>, rewrite: impl FnOnce(Option<&Path>)) -> String {
    let mut exe: Option<PathBuf> = None;
    let mut place: Option<u64> = None;
    let mut store = false;
    let mut killed = 0;
    let mut handles: Vec<HANDLE> = Vec::new();
    for (pid, name) in processes() {
        if !ROBLOX_EXES.contains(&name.as_str()) {
            continue;
        }
        store |= name == "windows10universal.exe";
        unsafe {
            let h = OpenProcess(
                PROCESS_TERMINATE | PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
                0,
                pid,
            );
            if h.is_null() {
                continue;
            }
            if exe.is_none() {
                exe = crate::game::exe_path_of(pid);
            }
            if place.is_none() {
                place = command_line(h).as_deref().and_then(place_id);
            }
            if TerminateProcess(h, 0) != 0 {
                killed += 1;
                handles.push(h);
            } else {
                CloseHandle(h);
            }
        }
    }
    for h in handles {
        unsafe {
            WaitForSingleObject(h, 5000);
            CloseHandle(h);
        }
    }
    if killed > 0 {
        std::thread::sleep(Duration::from_millis(700));
    }
    let exe = exe.filter(|p| !store && p.is_file()).or(installed);
    rewrite(exe.as_deref());

    let what = if killed > 0 { "Roblox перезапущен" } else { "Roblox запущен" };
    if let Some(id) = place {
        if shell_open(&format!("roblox://experiences/start?placeId={id}")) {
            return format!("✓ {what} — заходит обратно в ту же игру (сервер может быть другим).");
        }
    }
    if store {
        return "Roblox закрыт. Это версия из Microsoft Store — запусти её снова сам.".into();
    }
    if let Some(p) = exe {
        let dir = p.parent().map(Path::to_path_buf).unwrap_or_default();
        if std::process::Command::new(&p).current_dir(dir).spawn().is_ok() {
            return format!("✓ {what} с новыми настройками — выбери игру.");
        }
    }
    if killed > 0 {
        "Roblox закрыт, но запустить снова не получилось — открой его сам.".into()
    } else {
        "Roblox не найден на этом ПК.".into()
    }
}
