//! Вкладка «FPS»: ускорение ПК, пока идёт игра, и перезапуск Roblox.
//! Только обычные средства Windows (как в Диспетчере задач): приоритет процессов и схема питания.
//! В память игры ничего не пишем и не читаем — это не чит.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use std::time::Duration;

use windows_sys::core::GUID;
use windows_sys::Wdk::System::Threading::{NtQueryInformationProcess, ProcessCommandLineInformation};
use windows_sys::Win32::Foundation::{CloseHandle, LocalFree, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::System::Power::{PowerGetActiveScheme, PowerSetActiveScheme};
use windows_sys::Win32::System::ProcessStatus::K32EmptyWorkingSet;
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetPriorityClass, OpenProcess, SetPriorityClass, TerminateProcess, WaitForSingleObject,
    ABOVE_NORMAL_PRIORITY_CLASS, BELOW_NORMAL_PRIORITY_CLASS, HIGH_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
};
use windows_sys::Win32::System::Threading::{
    ProcessPowerThrottling, SetProcessInformation, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
    PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_STATE, PROCESS_QUERY_INFORMATION,
    PROCESS_SET_QUOTA,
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

/// Файл-страховка: какая схема питания была до нас. Если программа закроется аварийно
/// (или выключат свет), при следующем запуске вернём схему по нему.
fn power_file() -> Option<std::path::PathBuf> {
    Some(std::path::PathBuf::from(std::env::var_os("APPDATA")?).join("AutoClicker").join("power_prev.txt"))
}

fn guid_hex(g: &GUID) -> String {
    let mut s = format!("{:08x}{:04x}{:04x}", g.data1, g.data2, g.data3);
    for b in g.data4 {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

fn guid_parse(s: &str) -> Option<GUID> {
    u128::from_str_radix(s.trim(), 16).ok().map(GUID::from_u128)
}

/// При запуске: если в прошлый раз схема питания осталась нашей — вернуть прежнюю.
pub fn recover_power() {
    let Some(f) = power_file() else { return };
    let Ok(t) = std::fs::read_to_string(&f) else { return };
    if let Some(prev) = guid_parse(&t) {
        unsafe {
            let mut cur: *mut GUID = std::ptr::null_mut();
            if PowerGetActiveScheme(std::ptr::null_mut(), &mut cur) == 0 && !cur.is_null() {
                let c = *cur;
                LocalFree(cur as _);
                if same(&c, &GUID_HIGH_PERF) && !same(&prev, &GUID_HIGH_PERF) {
                    PowerSetActiveScheme(std::ptr::null_mut(), &prev);
                }
            }
        }
    }
    let _ = std::fs::remove_file(f);
}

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
    /// pid игры и её прежний приоритет у видеокарты
    gpu_prev: Option<(u32, i32)>,
    /// кому уже освободили память
    trimmed: Vec<u32>,
}

pub struct Want {
    pub prio: bool,
    pub background: bool,
    pub power: bool,
    /// не ждать нехватки памяти: сразу освобождать у тяжёлых фоновых программ
    pub trim_now: bool,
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

type KmtSet = unsafe extern "system" fn(HANDLE, i32) -> i32;
type KmtGet = unsafe extern "system" fn(HANDLE, *mut i32) -> i32;

/// Приоритет игры у ВИДЕОКАРТЫ (как приоритет процессора, только для GPU): когда видеокарту делят
/// браузер с видео, Discord, запись — кадры игры идут первыми. Вернуть прежний (None — не дала).
fn set_gpu_class(pid: u32, class: i32) -> Option<i32> {
    unsafe {
        let gdi = GetModuleHandleW(wide("gdi32.dll").as_ptr());
        if gdi.is_null() {
            return None;
        }
        let set = GetProcAddress(gdi, b"D3DKMTSetProcessSchedulingPriorityClass\0".as_ptr())?;
        let get = GetProcAddress(gdi, b"D3DKMTGetProcessSchedulingPriorityClass\0".as_ptr())?;
        let set: KmtSet = std::mem::transmute(set);
        let get: KmtGet = std::mem::transmute(get);
        let h = OpenProcess(PROCESS_SET_INFORMATION | PROCESS_QUERY_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut prev = 2i32; // NORMAL
        let _ = get(h, &mut prev);
        let ok = set(h, class) >= 0;
        CloseHandle(h);
        ok.then_some(prev)
    }
}

/// Не давать Windows «экономить» на игре (EcoQoS / Power Throttling): на ноутбуках и Windows 11
/// процесс иногда переводится на медленные ядра и низкие частоты. `on=false` — решает снова Windows.
fn set_no_throttle(pid: u32, on: bool) {
    unsafe {
        let h = OpenProcess(PROCESS_SET_INFORMATION, 0, pid);
        if h.is_null() {
            return;
        }
        let st = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: if on { PROCESS_POWER_THROTTLING_EXECUTION_SPEED } else { 0 },
            StateMask: 0,
        };
        SetProcessInformation(
            h,
            ProcessPowerThrottling,
            &st as *const _ as *const core::ffi::c_void,
            std::mem::size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        );
        CloseHandle(h);
    }
}

/// Свободной памяти меньше трети?
pub fn ram_tight() -> bool {
    unsafe {
        let mut m: MEMORYSTATUSEX = std::mem::zeroed();
        m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        GlobalMemoryStatusEx(&mut m) != 0 && m.ullTotalPhys > 0 && m.ullAvailPhys * 3 < m.ullTotalPhys
    }
}

/// Выгрузить из оперативной памяти то, что фоновая программа сейчас не использует (как делает сама
/// Windows, когда памяти мало, — только сразу). Игре достаётся больше памяти — меньше подлагиваний.
pub fn trim_memory(pid: u32) {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_SET_QUOTA, 0, pid);
        if !h.is_null() {
            K32EmptyWorkingSet(h);
            CloseHandle(h);
        }
    }
}

/// Выгрузить неиспользуемую память у тяжёлых фоновых программ (браузеры, лаунчеры)
/// сразу, не дожидаясь нехватки. Игру и системные процессы не трогаем. Возвращает, сколько очищено.
pub fn trim_background(game_pid: u32) -> usize {
    let mut n = 0;
    for (pid, exe) in processes() {
        if pid != game_pid && HEAVY.contains(&exe.as_str()) {
            trim_memory(pid);
            n += 1;
        }
    }
    n
}

/// Поменять класс приоритета; вернуть прежний (None — Windows не дала).
pub fn set_class(pid: u32, class: u32, only_if: Option<u32>) -> Option<u32> {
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
                // видеокарта — тоже игре в первую очередь, и без «экономии» на ней
                self.gpu_prev = set_gpu_class(pid, 4).map(|p| (pid, p));
                set_no_throttle(pid, true);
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
            self.trimmed.retain(|pid| procs.iter().any(|(p, _)| p == pid));
            let tight = ram_tight();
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
                    // память кончилась ИЛИ включено «освобождать сразу» — выгружаем один раз на процесс
                    if (tight || w.trim_now) && !self.trimmed.contains(pid) {
                        trim_memory(*pid);
                        self.trimmed.push(*pid);
                    }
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
                        if let Some(f) = power_file() {
                            let _ = std::fs::create_dir_all(f.parent().unwrap_or(std::path::Path::new(".")));
                            let _ = std::fs::write(f, guid_hex(&prev));
                        }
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
            set_no_throttle(pid, false);
        }
        if let Some((pid, prev)) = self.gpu_prev.take() {
            set_gpu_class(pid, prev);
        }
    }
    fn restore_background(&mut self) {
        for (pid, prev) in self.lowered.drain() {
            set_class(pid, prev, Some(BELOW_NORMAL_PRIORITY_CLASS));
        }
        self.trimmed.clear();
    }
    fn restore_power(&mut self) {
        if let Some(prev) = self.power_prev.take() {
            if let Some(f) = power_file() {
                let _ = std::fs::remove_file(f);
            }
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

/// id сервера (gameId=<guid>) из командной строки Roblox, если запускали «на конкретный сервер».
fn job_id(cmd: &str) -> Option<String> {
    let low = cmd.to_lowercase();
    for key in ["gameid%3d", "gameid=", "gameinstanceid%3d", "gameinstanceid="] {
        if let Some(i) = low.find(key) {
            let g: String = low[i + key.len()..].chars().take_while(|c| c.is_ascii_hexdigit() || *c == '-').collect();
            if g.len() == 36 {
                return Some(g);
            }
        }
    }
    None
}

/// Запущенные Roblox (и лаунчеры вроде Bloxstrap): имя процесса, placeId и id сервера из командной строки.
/// Саму командную строку наружу не отдаём — в ней билет входа.
pub fn roblox_launches() -> Vec<(String, Option<u64>, Option<String>)> {
    let mut v = Vec::new();
    for (pid, name) in processes() {
        let interesting = ROBLOX_EXES.contains(&name.as_str()) || name.contains("roblox") || name.contains("strap");
        if !interesting {
            continue;
        }
        let (mut place, mut job) = (None, None);
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if !h.is_null() {
                if let Some(c) = command_line(h) {
                    place = place_id(&c);
                    job = job_id(&c);
                }
                CloseHandle(h);
            }
        }
        v.push((name, place, job));
    }
    v
}

/// Откуда запущен Roblox (полный путь к exe) — для отчёта.
pub fn roblox_exe_paths() -> Vec<std::path::PathBuf> {
    let mut v: Vec<std::path::PathBuf> = processes()
        .into_iter()
        .filter(|(_, n)| ROBLOX_EXES.contains(&n.as_str()))
        .filter_map(|(pid, _)| crate::game::exe_path_of(pid))
        .collect();
    v.sort();
    v.dedup();
    v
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

// ---------------- видеокарта и запись Xbox (реестр текущего пользователя, без админа) ----------------

use windows_sys::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_DWORD, REG_SZ, RRF_RT_REG_DWORD,
    RRF_RT_REG_SZ,
};

const GPU_KEY: &str = "Software\\Microsoft\\DirectX\\UserGpuPreferences";
const GPU_HIGH: &str = "GpuPreference=2;";

fn reg_get_sz(key: &str, name: &str) -> Option<String> {
    let k = wide(key);
    let n = wide(name);
    let mut buf = [0u16; 512];
    let mut len = (buf.len() * 2) as u32;
    unsafe {
        let r = RegGetValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr(), RRF_RT_REG_SZ, null_mut(), buf.as_mut_ptr() as _, &mut len);
        if r != 0 {
            return None;
        }
    }
    let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..n]))
}

fn reg_set_sz(key: &str, name: &str, val: &str) -> bool {
    let k = wide(key);
    let n = wide(name);
    let v = wide(val);
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr(), REG_SZ, v.as_ptr() as _, (v.len() * 2) as u32) == 0 }
}

fn reg_get_dword(key: &str, name: &str) -> Option<u32> {
    let k = wide(key);
    let n = wide(name);
    let mut v = 0u32;
    let mut len = 4u32;
    unsafe {
        let r = RegGetValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr(), RRF_RT_REG_DWORD, null_mut(), &mut v as *mut u32 as _, &mut len);
        if r == 0 {
            Some(v)
        } else {
            None
        }
    }
}

fn reg_set_dword(key: &str, name: &str, v: u32) -> bool {
    let k = wide(key);
    let n = wide(name);
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr(), REG_DWORD, &v as *const u32 as _, 4) == 0 }
}

fn reg_delete(key: &str, name: &str) {
    let k = wide(key);
    let n = wide(name);
    unsafe {
        RegDeleteKeyValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr());
    }
}

const VFX_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\VisualEffects";
const VFX_NAME: &str = "VisualFXSetting";

/// Windows: «Визуальные эффекты — наилучшая производительность» (как галочка в «Параметры быстродействия»).
/// Возвращает прежнее значение строкой ("-" — значения не было) или None, если Windows не дала.
pub fn vfx_best_performance_on() -> Option<String> {
    let prev = reg_get_dword(VFX_KEY, VFX_NAME);
    if reg_set_dword(VFX_KEY, VFX_NAME, 2) {
        Some(prev.map(|v| v.to_string()).unwrap_or_else(|| "-".into()))
    } else {
        None
    }
}

/// Вернуть визуальные эффекты Windows как было ("-" — значения не было — удалить).
pub fn vfx_restore(prev: &str) {
    if prev == "-" {
        reg_delete(VFX_KEY, VFX_NAME);
    } else if let Ok(v) = prev.parse::<u32>() {
        reg_set_dword(VFX_KEY, VFX_NAME, v);
    }
}


/// «Мощная видеокарта» для всех установленных Roblox (то же, что Параметры → Дисплей → Графика).
/// На ноутбуках с двумя видеокартами Roblox иначе часто идёт на слабой встроенной.
/// Возвращает, сколько exe настроено.
pub fn set_gpu_high(on: bool, exes: &[PathBuf]) -> usize {
    let mut n = 0;
    for exe in exes {
        let name = exe.to_string_lossy().to_string();
        let cur = reg_get_sz(GPU_KEY, &name);
        if on {
            if cur.as_deref() == Some(GPU_HIGH) || reg_set_sz(GPU_KEY, &name, GPU_HIGH) {
                n += 1;
            }
        } else if cur.as_deref() == Some(GPU_HIGH) {
            reg_delete(GPU_KEY, &name);
        }
    }
    n
}

const DVR_KEY1: &str = "System\\GameConfigStore";
const DVR_KEY2: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\GameDVR";

/// Выключить фоновую запись Xbox Game Bar. Возвращает прежние значения ("a,b", 9 — не было),
/// чтобы потом вернуть как было.
const GM_KEY: &str = "Software\\Microsoft\\GameBar";

/// Игровой режим Windows (Параметры → Игры → Игровой режим). Возвращает, как было: "0"/"1"/"-" (не задано).
pub fn game_mode_on() -> String {
    let prev = reg_get_dword(GM_KEY, "AutoGameModeEnabled").map_or("-".to_string(), |v| v.to_string());
    reg_set_dword(GM_KEY, "AutoGameModeEnabled", 1);
    prev
}

pub fn game_mode_restore(prev: &str) {
    match prev {
        "-" => reg_delete(GM_KEY, "AutoGameModeEnabled"),
        "0" => {
            reg_set_dword(GM_KEY, "AutoGameModeEnabled", 0);
        }
        "1" => {
            reg_set_dword(GM_KEY, "AutoGameModeEnabled", 1);
        }
        _ => {}
    }
}

pub fn dvr_off() -> String {
    let a = reg_get_dword(DVR_KEY1, "GameDVR_Enabled").unwrap_or(9);
    let b = reg_get_dword(DVR_KEY2, "AppCaptureEnabled").unwrap_or(9);
    reg_set_dword(DVR_KEY1, "GameDVR_Enabled", 0);
    reg_set_dword(DVR_KEY2, "AppCaptureEnabled", 0);
    format!("{a},{b}")
}

pub fn dvr_restore(prev: &str) {
    let mut it = prev.split(',').map(|v| v.trim().parse::<u32>().unwrap_or(9));
    let (a, b) = (it.next().unwrap_or(9), it.next().unwrap_or(9));
    if a == 9 {
        reg_delete(DVR_KEY1, "GameDVR_Enabled");
    } else {
        reg_set_dword(DVR_KEY1, "GameDVR_Enabled", a);
    }
    if b == 9 {
        reg_delete(DVR_KEY2, "AppCaptureEnabled");
    } else {
        reg_set_dword(DVR_KEY2, "AppCaptureEnabled", b);
    }
}

// ---------------- белый экран после сворачивания ----------------

use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClientRect, GetWindow, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed,
    PostMessageW, SetWindowPos, GW_OWNER, SIZE_MAXIMIZED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, WM_SIZE,
};

/// Главное окно процесса (видимое, без владельца, самое большое).
pub fn main_window(pid: u32) -> HWND {
    struct Ctx {
        pid: u32,
        best: HWND,
        area: i64,
    }
    unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> BOOL {
        let c = &mut *(l as *mut Ctx);
        let mut p = 0u32;
        GetWindowThreadProcessId(h, &mut p);
        if p == c.pid && IsWindowVisible(h) != 0 && GetWindow(h, GW_OWNER).is_null() {
            let mut r: RECT = std::mem::zeroed();
            GetWindowRect(h, &mut r);
            let a = (r.right - r.left) as i64 * (r.bottom - r.top) as i64;
            if a >= c.area {
                c.area = a;
                c.best = h;
            }
        }
        1
    }
    let mut c = Ctx { pid, best: null_mut(), area: -1 };
    unsafe {
        EnumWindows(Some(cb), &mut c as *mut Ctx as LPARAM);
    }
    c.best
}

pub fn is_iconic(h: HWND) -> bool {
    !h.is_null() && unsafe { IsIconic(h) != 0 }
}

/// Заставить игру пересоздать картинку: как будто окно чуть-чуть потянули и вернули.
/// Помогает от белого/чёрного экрана после сворачивания в оконном режиме.
pub fn kick_redraw(h: HWND) {
    if h.is_null() {
        return;
    }
    unsafe {
        if IsIconic(h) != 0 {
            return;
        }
        if IsZoomed(h) != 0 {
            let mut c: RECT = std::mem::zeroed();
            GetClientRect(h, &mut c);
            let lp = ((c.bottom as u32 & 0xFFFF) << 16 | (c.right as u32 & 0xFFFF)) as LPARAM;
            PostMessageW(h, WM_SIZE, SIZE_MAXIMIZED as usize, lp);
            windows_sys::Win32::Graphics::Gdi::RedrawWindow(
                h,
                std::ptr::null(),
                null_mut(),
                windows_sys::Win32::Graphics::Gdi::RDW_INVALIDATE | windows_sys::Win32::Graphics::Gdi::RDW_FRAME,
            );
            return;
        }
        let mut r: RECT = std::mem::zeroed();
        GetWindowRect(h, &mut r);
        let (w, hh) = (r.right - r.left, r.bottom - r.top);
        let f = SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE;
        SetWindowPos(h, null_mut(), 0, 0, w + 1, hh, f);
        SetWindowPos(h, null_mut(), 0, 0, w, hh, f);
        windows_sys::Win32::Graphics::Gdi::RedrawWindow(
            h,
            std::ptr::null(),
            null_mut(),
            windows_sys::Win32::Graphics::Gdi::RDW_INVALIDATE
                | windows_sys::Win32::Graphics::Gdi::RDW_FRAME
                | windows_sys::Win32::Graphics::Gdi::RDW_ALLCHILDREN,
        );
    }
}

// ---------------- когда запущен Roblox (чтобы понять, видит ли он новые файлы) ----------------

/// Время запуска самого старого открытого Roblox (None — Roblox не запущен).
/// Roblox читает текстуры и звуки один раз при старте — всё, что записано позже, он увидит
/// только после перезапуска.
pub fn roblox_started() -> Option<std::time::SystemTime> {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::GetProcessTimes;
    let mut best: Option<std::time::SystemTime> = None;
    for (pid, name) in processes() {
        if !ROBLOX_EXES.contains(&name.as_str()) {
            continue;
        }
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                continue;
            }
            let z = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
            let (mut c, mut e, mut k, mut u) = (z, z, z, z);
            if GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u) != 0 {
                let v = ((c.dwHighDateTime as u64) << 32) | c.dwLowDateTime as u64;
                if v > 116_444_736_000_000_000 {
                    let t = std::time::UNIX_EPOCH + Duration::from_nanos((v - 116_444_736_000_000_000) * 100);
                    if best.map_or(true, |b| t < b) {
                        best = Some(t);
                    }
                }
            }
            CloseHandle(h);
        }
    }
    best
}

// ---------------- доп. настройки Windows для игр (всё в реестре текущего пользователя) ----------------

const DX_GLOBAL: &str = "DirectXUserGlobalSettings";
const SWAP_KEY: &str = "SwapEffectUpgradeEnable";

/// «Оптимизация оконных игр» (Windows 11: Параметры → Дисплей → Графика → Доп. параметры).
/// Меньше задержка и выше FPS в оконном/безрамочном режиме. Возвращает, как было ("-" — не задано).
pub fn win_opt_on() -> String {
    let cur = reg_get_sz(GPU_KEY, DX_GLOBAL);
    let mut parts: Vec<String> = cur
        .as_deref()
        .unwrap_or("")
        .split(';')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && !s.starts_with(SWAP_KEY))
        .collect();
    parts.push(format!("{SWAP_KEY}=1"));
    let val = parts.join(";") + ";";
    reg_set_sz(GPU_KEY, DX_GLOBAL, &val);
    cur.unwrap_or_else(|| "-".into())
}

pub fn win_opt_restore(prev: &str) {
    if prev.is_empty() {
        return;
    }
    if prev == "-" {
        reg_delete(GPU_KEY, DX_GLOBAL);
    } else {
        reg_set_sz(GPU_KEY, DX_GLOBAL, prev);
    }
}

pub fn win_opt_is_on() -> bool {
    reg_get_sz(GPU_KEY, DX_GLOBAL).map_or(false, |v| v.contains(&format!("{SWAP_KEY}=1")))
}

const LAYERS: &str = "Software\\Microsoft\\Windows NT\\CurrentVersion\\AppCompatFlags\\Layers";
const FSO: &str = "DISABLEDXMAXIMIZEDWINDOWEDMODE";

/// «Отключить оптимизацию во весь экран» для Roblox (как галочка в Свойствах exe → Совместимость).
/// Вместе с «Настоящим полным экраном» даёт честный полноэкранный режим. Возвращает, сколько exe.
pub fn set_fso_off(on: bool, exes: &[PathBuf]) -> usize {
    let mut n = 0;
    for exe in exes {
        let name = exe.to_string_lossy().to_string();
        let cur = reg_get_sz(LAYERS, &name);
        let has = cur.as_deref().map_or(false, |c| c.split_whitespace().any(|t| t == FSO));
        if on {
            if has {
                n += 1;
                continue;
            }
            let val = match cur.as_deref().map(str::trim) {
                Some(c) if !c.is_empty() => {
                    if c.starts_with('~') {
                        format!("{c} {FSO}")
                    } else {
                        format!("~ {c} {FSO}")
                    }
                }
                _ => format!("~ {FSO}"),
            };
            if reg_set_sz(LAYERS, &name, &val) {
                n += 1;
            }
        } else if has {
            let rest: Vec<&str> = cur.as_deref().unwrap_or("").split_whitespace().filter(|t| *t != FSO).collect();
            if rest.iter().all(|t| *t == "~") {
                reg_delete(LAYERS, &name);
            } else {
                reg_set_sz(LAYERS, &name, &rest.join(" "));
            }
        }
    }
    n
}

/// «Повышенная точность указателя» Windows выключена — мышь без ускорения, прицел точнее.
/// Возвращает, как было: "порог1,порог2,ускорение".
pub fn mouse_precise_on() -> String {
    use windows_sys::Win32::UI::WindowsAndMessaging::SystemParametersInfoW;
    let mut cur = [6i32, 10, 1];
    unsafe {
        if SystemParametersInfoW(3 /* SPI_GETMOUSE */, 0, cur.as_mut_ptr() as _, 0) == 0 {
            return String::new();
        }
        let mut off = [0i32, 0, 0];
        SystemParametersInfoW(4 /* SPI_SETMOUSE */, 0, off.as_mut_ptr() as _, 3 /* в профиль + всем окнам */);
    }
    format!("{},{},{}", cur[0], cur[1], cur[2])
}

pub fn mouse_restore(prev: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::SystemParametersInfoW;
    let v: Vec<i32> = prev.split(',').filter_map(|s| s.trim().parse().ok()).collect();
    if v.len() != 3 {
        return;
    }
    let mut m = [v[0], v[1], v[2]];
    unsafe {
        SystemParametersInfoW(4, 0, m.as_mut_ptr() as _, 3);
    }
}

pub fn mouse_accel_on() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::SystemParametersInfoW;
    let mut cur = [0i32; 3];
    unsafe { SystemParametersInfoW(3, 0, cur.as_mut_ptr() as _, 0) != 0 && cur[2] != 0 }
}

// ---------------- залипание клавиш и анимации окон (настройки Windows текущего пользователя) ----------------

#[repr(C)]
struct AccFlags {
    cb: u32,
    flags: u32,
}

#[repr(C)]
#[allow(dead_code)]
struct FilterKeys {
    cb: u32,
    flags: u32,
    wait: u32,
    delay: u32,
    repeat: u32,
    bounce: u32,
}

/// «горячая клавиша» специальных возможностей (Shift ×5, долгий правый Shift, долгий NumLock)
const HOTKEY_ACTIVE: u32 = 0x4;

/// Shift ×5, долгий правый Shift и NumLock больше не открывают окно «Залипание / Фильтрация клавиш»
/// посреди игры (сами функции, если включены, не трогаем). Возвращает, как было: "s,f,t" ("" — не вышло).
pub fn sticky_off() -> String {
    use windows_sys::Win32::UI::WindowsAndMessaging::SystemParametersInfoW;
    unsafe {
        let mut s = AccFlags { cb: 8, flags: 0 };
        let mut t = AccFlags { cb: 8, flags: 0 };
        let mut f = FilterKeys { cb: 24, flags: 0, wait: 0, delay: 0, repeat: 0, bounce: 0 };
        if SystemParametersInfoW(0x3A /* SPI_GETSTICKYKEYS */, 8, &mut s as *mut AccFlags as _, 0) == 0 {
            return String::new();
        }
        SystemParametersInfoW(0x32 /* SPI_GETFILTERKEYS */, 24, &mut f as *mut FilterKeys as _, 0);
        SystemParametersInfoW(0x34 /* SPI_GETTOGGLEKEYS */, 8, &mut t as *mut AccFlags as _, 0);
        let prev = format!("{},{},{}", s.flags, f.flags, t.flags);
        s.flags &= !HOTKEY_ACTIVE;
        f.flags &= !HOTKEY_ACTIVE;
        t.flags &= !HOTKEY_ACTIVE;
        SystemParametersInfoW(0x3B /* SPI_SETSTICKYKEYS */, 8, &mut s as *mut AccFlags as _, 3);
        SystemParametersInfoW(0x33 /* SPI_SETFILTERKEYS */, 24, &mut f as *mut FilterKeys as _, 3);
        SystemParametersInfoW(0x35 /* SPI_SETTOGGLEKEYS */, 8, &mut t as *mut AccFlags as _, 3);
        prev
    }
}

pub fn sticky_restore(prev: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::SystemParametersInfoW;
    let v: Vec<u32> = prev.split(',').filter_map(|s| s.trim().parse().ok()).collect();
    if v.len() != 3 {
        return;
    }
    unsafe {
        let mut s = AccFlags { cb: 8, flags: 0 };
        let mut t = AccFlags { cb: 8, flags: 0 };
        let mut f = FilterKeys { cb: 24, flags: 0, wait: 0, delay: 0, repeat: 0, bounce: 0 };
        SystemParametersInfoW(0x3A, 8, &mut s as *mut AccFlags as _, 0);
        SystemParametersInfoW(0x32, 24, &mut f as *mut FilterKeys as _, 0);
        SystemParametersInfoW(0x34, 8, &mut t as *mut AccFlags as _, 0);
        // возвращаем только «горячую клавишу» — остальное могли поменять уже после нас
        s.flags = (s.flags & !HOTKEY_ACTIVE) | (v[0] & HOTKEY_ACTIVE);
        f.flags = (f.flags & !HOTKEY_ACTIVE) | (v[1] & HOTKEY_ACTIVE);
        t.flags = (t.flags & !HOTKEY_ACTIVE) | (v[2] & HOTKEY_ACTIVE);
        SystemParametersInfoW(0x3B, 8, &mut s as *mut AccFlags as _, 3);
        SystemParametersInfoW(0x33, 24, &mut f as *mut FilterKeys as _, 3);
        SystemParametersInfoW(0x35, 8, &mut t as *mut AccFlags as _, 3);
    }
}

/// Окно «Залипание клавиш» по Shift ×5 сейчас выключено.
pub fn sticky_is_off() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::SystemParametersInfoW;
    let mut s = AccFlags { cb: 8, flags: 0 };
    unsafe { SystemParametersInfoW(0x3A, 8, &mut s as *mut AccFlags as _, 0) != 0 && s.flags & HOTKEY_ACTIVE == 0 }
}

/// «Без анимаций и прозрачности окон Windows»: сворачивание/Alt+Tab сразу + DWM без прозрачности.
/// Прозрачность — «Параметры → Персонализация → Цвета → Эффекты»; слегка разгружает слабые видеокарты.
/// Возвращает, как было: "мин,клиент;прозрачность" ("-" — ключа не было; "" — не вышло).
const TP_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize";

pub fn anim_off() -> String {
    use windows_sys::Win32::UI::WindowsAndMessaging::SystemParametersInfoW;
    unsafe {
        let mut a = [8u32, 0]; // ANIMATIONINFO { cbSize, iMinAnimate }
        if SystemParametersInfoW(0x48 /* SPI_GETANIMATION */, 8, a.as_mut_ptr() as _, 0) == 0 {
            return String::new();
        }
        let mut ca: i32 = 1;
        SystemParametersInfoW(0x1042 /* SPI_GETCLIENTAREAANIMATION */, 0, &mut ca as *mut i32 as _, 0);
        let tp = reg_get_dword(TP_KEY, "EnableTransparency").map(|v| v.to_string()).unwrap_or_else(|| "-".into());
        reg_set_dword(TP_KEY, "EnableTransparency", 0);
        let prev = format!("{},{};{}", a[1], ca, tp);
        let mut off = [8u32, 0];
        SystemParametersInfoW(0x49 /* SPI_SETANIMATION */, 8, off.as_mut_ptr() as _, 3);
        SystemParametersInfoW(0x1043 /* SPI_SETCLIENTAREAANIMATION */, 0, null_mut(), 3);
        prev
    }
}

pub fn anim_restore(prev: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::SystemParametersInfoW;
    // старый формат "мин,клиент" — только анимации; новый "мин,клиент;прозрачность"
    let (anim, tp) = match prev.split_once(';') {
        Some((a, b)) => (a, Some(b)),
        None => (prev, None),
    };
    let v: Vec<u32> = anim.split(',').filter_map(|s| s.trim().parse().ok()).collect();
    if v.len() == 2 {
        unsafe {
            let mut a = [8u32, v[0]];
            SystemParametersInfoW(0x49, 8, a.as_mut_ptr() as _, 3);
            SystemParametersInfoW(0x1043, 0, v[1] as usize as *mut core::ffi::c_void, 3);
        }
    }
    if let Some(tp) = tp {
        match tp.trim() {
            "-" => reg_delete(TP_KEY, "EnableTransparency"),
            v => {
                if let Ok(n) = v.parse::<u32>() {
                    reg_set_dword(TP_KEY, "EnableTransparency", n);
                }
            }
        }
    }
}

// ---------------- ClearType: чёткость текста на мониторе ----------------

/// Включён ли ClearType (тип сглаживания шрифтов 2, FE_FONTSMOOTHINGCLEARTYPE).
pub fn cleartype() -> Option<bool> {
    use windows_sys::Win32::UI::WindowsAndMessaging::SystemParametersInfoW;
    const SPI_GETFONTSMOOTHINGTYPE: u32 = 0x200A;
    let mut t: u32 = 0;
    let ok = unsafe { SystemParametersInfoW(SPI_GETFONTSMOOTHINGTYPE, 0, &mut t as *mut u32 as _, 0) };
    if ok == 0 {
        None
    } else {
        Some(t == 2)
    }
}

/// Переключить ClearType. `on` — субпиксельное сглаживание (как в «Параметрах → Персонализация → Шрифты»).
/// Возвращает текст ошибки, если Windows не дала поменять.
pub fn set_cleartype(on: bool) -> Result<(), String> {
    use windows_sys::Win32::UI::WindowsAndMessaging::SystemParametersInfoW;
    const SPI_SETFONTSMOOTHING: u32 = 0x006B;
    const SPI_SETFONTSMOOTHINGTYPE: u32 = 0x200B;
    const FE_FONTSMOOTHINGSTANDARD: u32 = 1;
    const FE_FONTSMOOTHINGCLEARTYPE: u32 = 2;
    unsafe {
        // сглаживание вообще должно быть включено — иначе тип не применяется
        if SystemParametersInfoW(SPI_SETFONTSMOOTHING, 1, std::ptr::null_mut(), 3 /* UPDATEINIFILE | SENDWININICHANGE */) == 0 {
            return Err("Windows не дала включить сглаживание шрифтов".into());
        }
        let t = if on { FE_FONTSMOOTHINGCLEARTYPE } else { FE_FONTSMOOTHINGSTANDARD };
        if SystemParametersInfoW(SPI_SETFONTSMOOTHINGTYPE, 0, t as *mut u32 as _, 3) == 0 {
            return Err("Windows не дала переключить тип сглаживания шрифтов".into());
        }
    }
    Ok(())
}
