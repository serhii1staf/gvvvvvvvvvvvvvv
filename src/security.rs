//! Безопасность: проверка ПК на зловреды и майнеры + удаление программ.
//!
//! Эвристика (как в большинстве антивирусов): сигнатуры известных майнеров,
//! подозрительные пути, командные строки, автозагрузка, планировщик, службы,
//! сетевые соединения с пулами, высокая загрузка CPU. 100% гарантии не бывает —
//! поэтому удаление всегда через диалог с объяснением и через карантин (восстановимо).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, TerminateProcess, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
};
use windows_sys::Win32::System::SystemInformation::{GetSystemInfo, SYSTEM_INFO};

fn ncpu() -> u32 {
    unsafe {
        let mut si: SYSTEM_INFO = std::mem::zeroed();
        GetSystemInfo(&mut si);
        si.dwNumberOfProcessors.max(1)
    }
}

/// Файлы (пути), которые сканер нашёл — уходят в отчёт.
#[derive(Clone, PartialEq)]
pub enum Act {
    /// Убить процесс (если pid != 0) и переместить файл в карантин.
    File(PathBuf),
    /// Удалить значение из автозагрузки реестра.
    RegValue { machine: bool, subkey: String, value: String },
    /// Удалить задание планировщика: schtasks /Delete /TN <name> /F.
    Task(String),
    /// Автоматически не трогаем: показываем совет (например, службу без прав не удалить).
    Info(String),
    /// Чинится только с правами администратора: PowerShell-скрипт (сначала объясняем, потом Windows спросит).
    Elevated(String),
}

#[derive(Clone)]
pub struct Threat {
    /// Что нашли («Майнер XMRig», «Подозрительная автозагрузка»…)
    pub title: String,
    /// Путь к файлу / ключ реестра / имя задания — что видит пользователь
    pub where_: String,
    /// Почему подозрительно
    pub why: String,
    /// Высокая уверенность (точно похоже на майнер/зловред)
    pub high: bool,
    pub pid: u32,
    pub act: Act,
}

/// Установленная программа (для вкладки «Программы»).
#[derive(Clone)]
pub struct InstalledApp {
    pub name: String,
    pub publisher: String,
    pub version: String,
    /// КБ (0 — не указано)
    pub size_kb: u64,
    pub uninstall: String,
    /// Тихая строка удаления есть
    pub quiet: bool,
}

// ---------------- эвристики ----------------

/// Имена файлов известных майнеров (нижний регистр, без расширения).
const MINER_TOKENS: &[&str] = &[
    "xmrig", "xmr-stak", "xmrstak", "cpuminer", "minerd", "ccminer", "ethminer", "claymore", "phoenixminer",
    "t-rex", "trex", "nbminer", "lolminer", "gminer", "miniz", "wildrig", "srbminer", "sgminer", "cgminer",
    "bfgminer", "teamredminer", "nicehash", "excavator", "cudominer", "ewbf", "rigelminer", "bzminer", "nanominer",
    "verusminer", "kageminer", "z-enemy", "lol-pools", "wintermin",
];

/// Маркеры в командной строке (нижний регистр) — подключение к майнинг-пулу.
const CMD_STRONG: &[&str] = &[
    "stratum+tcp", "stratum+ssl", "stratum+http", "stratum+tls", "-o stratum", "-o tcp://", "pool.supportxmr",
    "pool.minexmr", "minexmr", "xmrpool", "supportxmr", "--donate-level", "--donate ", "nicehash", "randomx",
    "hashvault", "heropool", "moneroocean", "--coin monero", "-a randomx", "--cpu-max-threads-hint", "kawpow",
    "progpow", "cryptonight", "cn/r", "cn-lite", "--tls --coin",
];
const CMD_WEAK: &[&str] = &["--algo", "--opencl-platform", "--cuda-devices", "--wallet", "--cpu-priority", "--api-port", "-k "];

/// Порты, типичные для майнинг-пулов (stratum).
const MINER_PORTS: &[u16] = &[
    3333, 3334, 3335, 3336, 4444, 4445, 5555, 5556, 6666, 7777, 7778, 9999, 14433, 14444, 15555, 16666, 19999,
    20555, 20777, 3357, 42069, 45560, 45700, 5050, 5051, 16110, 16111, 18088, 20580,
];

/// Процессы, которым мы не верим (белые списки): браузеры и системные, порты у них обычные.
const NET_WHITELIST: &[&str] = &[
    "chrome.exe", "msedge.exe", "firefox.exe", "opera.exe", "brave.exe", "vivaldi.exe", "iexplore.exe", "steam.exe",
    "steamwebhelper.exe", "epicgameslauncher.exe", "riotclientservices.exe", "battle.net.exe", "explorer.exe",
    "discord.exe", "telegram.exe", "spotify.exe", "robloxplayerbeta.exe", "svchost.exe", "system", "wininit.exe",
    "services.exe", "lsass.exe", "SearchHost.exe", "SearchApp.exe", "Widgets.exe", "TextInputHost.exe",
];

/// Папки, где нормальных программ почти не бывает.
fn suspicious_dir(p: &str) -> bool {
    let l = p.to_lowercase();
    l.contains("\\temp\\")
        || l.contains("\\tmp\\")
        || l.contains("\\appdata\\local\\temp\\")
        || l.contains("\\users\\public\\")
        || l.contains("\\windows\\temp\\")
        || l.contains("\\programdata\\temp\\")
        || l.contains("\\appdata\\roaming\\") // обычный exe прямо в roaming — странно
}

/// Имя файла «под нормальное» (svchost/update) в подозрительной папке.
const CAMO_NAMES: &[&str] = &[
    "svchost", "service", "update", "runtime", "helper", "host", "system", "security", "driver", "audio", "print",
    "spool", "winlogon", "wininit", "csrss", "lsass", "taskhost",
];

fn name_stem(path: &str) -> String {
    let file = path.rsplit(['\\', '/']).next().unwrap_or(path).to_lowercase();
    file.strip_suffix(".exe")
        .or_else(|| file.strip_suffix(".scr"))
        .or_else(|| file.strip_suffix(".bat"))
        .or_else(|| file.strip_suffix(".cmd"))
        .or_else(|| file.strip_suffix(".ps1"))
        .or_else(|| file.strip_suffix(".com"))
        .or_else(|| file.strip_suffix(".vbs"))
        .unwrap_or(&file)
        .to_string()
}

fn exe_name(path: &str) -> String {
    path.rsplit(['\\', '/']).next().unwrap_or(path).to_lowercase()
}

/// Совпадение по списку токенов майнеров.
fn miner_stem_hit(l: &str) -> Option<String> {
    MINER_TOKENS.iter().find(|t| l.contains(**t)).map(|t| t.to_string())
}

fn cmd_hit(l: &str) -> Option<(bool, String)> {
    if let Some(t) = CMD_STRONG.iter().find(|t| l.contains(**t)) {
        return Some((true, t.to_string()));
    }
    if let Some(t) = CMD_WEAK.iter().find(|t| l.contains(**t)) {
        return Some((false, t.to_string()));
    }
    None
}

// ---------------- сырые вызовы (чтобы не тянуть лишние зависимости) ----------------

type Hkey = *mut core::ffi::c_void;
const HKEY_CURRENT_USER: Hkey = 0x8000_0001usize as Hkey;
const HKEY_LOCAL_MACHINE: Hkey = 0x8000_0002usize as Hkey;
const KEY_READ: u32 = 0x0002_0019;
const KEY_WOW64_32KEY: u32 = 0x0000_0200;
const KEY_WOW64_64KEY: u32 = 0x0000_0100;
const ERROR_NO_MORE_ITEMS: i32 = 259;
const REG_SZ: u32 = 1;
const REG_EXPAND_SZ: u32 = 2;
const REG_DWORD: u32 = 4;
const REG_QWORD: u32 = 11;
const REG_MULTI_SZ: u32 = 7;

extern "system" {
    fn RegOpenKeyExW(h: Hkey, sub: *const u16, opt: u32, sam: u32, out: *mut Hkey) -> i32;
    fn RegEnumKeyExW(
        h: Hkey,
        i: u32,
        name: *mut u16,
        name_len: *mut u32,
        reserved: *mut u32,
        cls: *mut u16,
        cls_len: *mut u32,
        last: *mut core::ffi::c_void,
    ) -> i32;
    fn RegQueryValueExW(
        h: Hkey,
        name: *const u16,
        reserved: *const u32,
        ty: *mut u32,
        data: *mut u8,
        size: *mut u32,
    ) -> i32;
    fn RegDeleteValueW(h: Hkey, name: *const u16) -> i32;
    fn RegEnumValueW(
        h: Hkey,
        i: u32,
        name: *mut u16,
        name_len: *mut u32,
        reserved: *mut u32,
        ty: *mut u32,
        data: *mut u8,
        size: *mut u32,
    ) -> i32;
    fn RegCloseKey(h: Hkey) -> i32;
    fn ExpandEnvironmentStringsW(src: *const u16, dst: *mut u16, size: u32) -> u32;
    fn GetExtendedTcpTable(
        table: *mut u8,
        size: *mut u32,
        order: i32,
        af: u32,
        class: u32,
        reserved: u32,
    ) -> u32;
    fn NtQueryInformationProcess(
        handle: windows_sys::Win32::Foundation::HANDLE,
        class: u32,
        info: *mut u8,
        len: u32,
        ret: *mut u32,
    ) -> i32;
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn from_wide(w: &[u16]) -> String {
    let n = w.iter().position(|&c| c == 0).unwrap_or(w.len());
    String::from_utf16_lossy(&w[..n])
}

/// Значение реестра как строка (с раскрытием %VAR%).
fn reg_string(hk: Hkey, name: &str) -> Option<String> {
    unsafe {
        let wname = wide(name);
        let mut ty: u32 = 0;
        let mut size: u32 = 0;
        let r = RegQueryValueExW(hk, wname.as_ptr(), std::ptr::null(), &mut ty, std::ptr::null_mut(), &mut size);
        if r != 0 || size == 0 {
            return None;
        }
        let mut buf = vec![0u8; size as usize];
        let r = RegQueryValueExW(hk, wname.as_ptr(), std::ptr::null(), &mut ty, buf.as_mut_ptr(), &mut size);
        if r != 0 {
            return None;
        }
        match ty {
            REG_SZ | REG_EXPAND_SZ => {
                let u16s: Vec<u16> = buf[..size as usize].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                let s = from_wide(&u16s);
                if ty == REG_EXPAND_SZ {
                    Some(expand_env(&s))
                } else {
                    Some(s)
                }
            }
            _ => None,
        }
    }
}

fn reg_dword(hk: Hkey, name: &str) -> Option<u32> {
    unsafe {
        let wname = wide(name);
        let mut ty: u32 = 0;
        let mut buf = [0u8; 8];
        let mut size: u32 = buf.len() as u32;
        let r = RegQueryValueExW(hk, wname.as_ptr(), std::ptr::null(), &mut ty, buf.as_mut_ptr(), &mut size);
        if r != 0 || (ty != REG_DWORD && ty != REG_QWORD) {
            return None;
        }
        Some(u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]))
    }
}

fn expand_env(s: &str) -> String {
    let src = wide(s);
    unsafe {
        let n = ExpandEnvironmentStringsW(src.as_ptr(), std::ptr::null_mut(), 0);
        if n == 0 {
            return s.to_string();
        }
        let mut dst = vec![0u16; n as usize];
        let m = ExpandEnvironmentStringsW(src.as_ptr(), dst.as_mut_ptr(), n);
        if m == 0 || m > n {
            return s.to_string();
        }
        from_wide(&dst)
    }
}

struct RegKey(Hkey);
impl Drop for RegKey {
    fn drop(&mut self) {
        unsafe {
            if !self.0.is_null() {
                RegCloseKey(self.0);
            }
        }
    }
}

fn reg_open(root: Hkey, sub: &str, view: u32) -> Option<RegKey> {
    let w = wide(sub);
    let mut out: Hkey = std::ptr::null_mut();
    let r = unsafe { RegOpenKeyExW(root, w.as_ptr(), 0, KEY_READ | view, &mut out) };
    if r != 0 || out.is_null() {
        None
    } else {
        Some(RegKey(out))
    }
}

fn reg_subkeys(hk: &RegKey) -> Vec<String> {
    let mut out = Vec::new();
    for i in 0..4096u32 {
        let mut name = [0u16; 256];
        let mut len = name.len() as u32;
        let r = unsafe { RegEnumKeyExW(hk.0, i, name.as_mut_ptr(), &mut len, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) };
        if r == ERROR_NO_MORE_ITEMS {
            break;
        }
        if r != 0 {
            break;
        }
        out.push(String::from_utf16_lossy(&name[..len as usize]));
    }
    out
}

// ---------------- процессы ----------------

fn exe_path(pid: u32) -> Option<String> {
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
        Some(String::from_utf16_lossy(&buf[..len as usize]))
    }
}

/// Командная строка процесса (NtQueryInformationProcess, класс 60 = ProcessCommandLineInformation).
fn command_line(pid: u32) -> Option<String> {
    const PROCESS_COMMAND_LINE_INFORMATION: u32 = 60;
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut size: u32 = 0;
        // первый вызов — узнаём нужный размер
        NtQueryInformationProcess(h, PROCESS_COMMAND_LINE_INFORMATION, std::ptr::null_mut(), 0, &mut size);
        if size < 16 || size > 1 << 20 {
            CloseHandle(h);
            return None;
        }
        let mut buf = vec![0u8; size as usize];
        let r = NtQueryInformationProcess(h, PROCESS_COMMAND_LINE_INFORMATION, buf.as_mut_ptr(), size, &mut size);
        CloseHandle(h);
        if r != 0 {
            return None;
        }
        // UNICODE_STRING { USHORT Length, USHORT MaximumLength, PWSTR Buffer }
        if buf.len() < 16 {
            return None;
        }
        let len = u16::from_le_bytes([buf[0], buf[1]]) as usize;
        let ptr = u64::from_le_bytes(buf[8..16].try_into().ok()?) as usize;
        // строка должна лежать внутри нашего буфера
        let base = buf.as_ptr() as usize;
        if ptr < base || ptr + len > base + buf.len() || len < 2 {
            return None;
        }
        let u16s: &[u16] = std::slice::from_raw_parts(ptr as *const u16, len / 2);
        Some(String::from_utf16_lossy(u16s))
    }
}

fn cpu_times(pid: u32) -> Option<(u64, u64)> {
    use windows_sys::Win32::Foundation::FILETIME;
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let z = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let (mut c, mut e, mut k, mut u) = (z, z, z, z);
        let ok = windows_sys::Win32::System::Threading::GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u);
        CloseHandle(h);
        if ok == 0 {
            return None;
        }
        let ft = |f: &FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
        Some((ft(&k) + ft(&u), ft(&c)))
    }
}

fn snapshot_pids() -> Vec<u32> {
    let mut out = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap.is_null() || snap == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
            return out;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut e) != 0;
        while ok {
            out.push(e.th32ProcessID);
            ok = Process32NextW(snap, &mut e) != 0;
        }
        CloseHandle(snap);
    }
    out
}

// ---------------- сеть ----------------

#[repr(C)]
struct TcpRowOwnerPid {
    state: u32,
    local_addr: u32,
    local_port: u32,
    remote_addr: u32,
    remote_port: u32,
    pid: u32,
}

/// (pid, remote ip, remote port) установленных соединений.
fn tcp_connections() -> Vec<(u32, String, u16)> {
    const AF_INET: u32 = 2;
    const TCP_TABLE_OWNER_PID_ALL: u32 = 5;
    const MIB_TCP_STATE_ESTAB: u32 = 5;
    let mut out = Vec::new();
    unsafe {
        let mut size: u32 = 0;
        // первый вызов — размер таблицы
        GetExtendedTcpTable(std::ptr::null_mut(), &mut size, 0, AF_INET, TCP_TABLE_OWNER_PID_ALL, 0);
        if size < 4 || size > 256 * 1024 * 1024 {
            return out;
        }
        let mut buf = vec![0u8; size as usize];
        let r = GetExtendedTcpTable(buf.as_mut_ptr(), &mut size, 0, AF_INET, TCP_TABLE_OWNER_PID_ALL, 0);
        if r != 0 {
            return out;
        }
        let count = u32::from_le_bytes(buf[..4].try_into().unwrap_or([0; 4])) as usize;
        let row = std::mem::size_of::<TcpRowOwnerPid>();
        for i in 0..count {
            let off = 4 + i * row;
            if off + row > buf.len() {
                break;
            }
            let r0: TcpRowOwnerPid = unsafe { std::ptr::read_unaligned(buf.as_ptr().add(off) as *const TcpRowOwnerPid) };
            if r0.state != MIB_TCP_STATE_ESTAB {
                continue;
            }
            let ip = std::net::Ipv4Addr::from(u32::from_be(r0.remote_addr));
            let p = r0.remote_port;
            let port = ((p & 0xFF) << 8 | (p >> 8) & 0xFF) as u16;
            out.push((r0.pid, ip.to_string(), port));
        }
    }
    out
}

// ---------------- сканер ----------------

/// Хотим ли мы остановить сканер (пока не используется извне — поток один).
pub static SCANNING: AtomicBool = AtomicBool::new(false);
/// Живой прогресс проверки (читает окно): текущая фаза 1..=7, сколько объектов уже проверено в ней.
pub static SCAN_PHASE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
pub static SCAN_NOW: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// Что и сколько проверено — заполняется по фазам, показываем пользователю после проверки.
static SCAN_STATS: std::sync::Mutex<Vec<(&'static str, u64)>> = std::sync::Mutex::new(Vec::new());
/// Сколько заняла последняя проверка, мс.
pub static SCAN_ELAPSED_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Сколько фаз проверки.
pub const SCAN_PHASES: u32 = 7;
/// Названия фаз для экрана прогресса.
pub const SCAN_PHASE_NAMES: [&str; 7] = [
    "процессы и нагрузка на процессор",
    "автозагрузка (реестр и папки)",
    "задания планировщика",
    "службы Windows",
    "соединения с майнинг-пулами",
    "приёмы маскировки (hosts, IFEO, Защитник, Winlogon)",
    "глубокий анализ файлов в Temp, Downloads и на Рабочем столе",
];

pub fn scan_stats() -> Vec<(&'static str, u64)> {
    SCAN_STATS.lock().map(|g| g.clone()).unwrap_or_default()
}

fn scan_now_add(n: u64) {
    SCAN_NOW.fetch_add(n, Relaxed);
}

fn scan_phase(phase: u32) {
    SCAN_PHASE.store(phase, Relaxed);
    SCAN_NOW.store(0, Relaxed);
}

fn scan_done(name: &'static str, count: u64) {
    if let Ok(mut g) = SCAN_STATS.lock() {
        g.push((name, count));
    }
}

/// Точка входа: полная проверка. Блокирующая (несколько секунд) — звать из фонового потока.
pub fn scan_all() -> Vec<Threat> {
    let started = std::time::Instant::now();
    SCANNING.store(true, Relaxed);
    SCAN_PHASE.store(0, Relaxed);
    if let Ok(mut g) = SCAN_STATS.lock() {
        g.clear();
    }
    let mut out: Vec<Threat> = Vec::new();

    // ---------- 1. процессы ----------
    scan_phase(1);
    let pids = snapshot_pids();
    scan_now_add(pids.len() as u64);
    // первая выборка для CPU — потом подождём и сравним
    let cpu_started = std::time::Instant::now();
    let t0 = cpu_times_all(&pids);
    std::thread::sleep(std::time::Duration::from_millis(1200));
    let elapsed = cpu_started.elapsed().as_nanos() as u64; // наносекунды
    let t1 = cpu_times_all(&pids);
    let cores = ncpu() as f64;

    for &pid in &pids {
        let Some(path) = exe_path(pid) else { continue };
        let stem = name_stem(&path);
        let exe = exe_name(&path);
        // самого себя и системные — пропускаем
        if exe == exe_name(&std::env::current_exe().ok().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()) {
            continue;
        }
        let cmd = command_line(pid).unwrap_or_default().to_lowercase();
        let cmd_strong = cmd_hit(&cmd);
        let stem_hit = miner_stem_hit(&stem);
        let sus_dir = suspicious_dir(&path);
        // высокая загрузка CPU
        let cpu = match (t0.get(&pid), t1.get(&pid)) {
            (Some((k0, _)), Some((k1, _))) => {
                // d_cpu — 100-нс интервалы; elapsed — наносекунды; корыт = cores
                let d_cpu_ns = (k1.saturating_sub(*k0)) as f64 * 100.0;
                if elapsed > 0 {
                    d_cpu_ns / (elapsed as f64 * cores)
                } else {
                    0.0
                }
            }
            _ => 0.0,
        };
        let is_system_path = {
            let l = path.to_lowercase();
            l.contains("\\windows\\system32\\") || l.contains("\\windows\\syswow64\\") || l.contains("\\program files\\") || l.contains("\\program files (x86)\\")
        };
        let mut high = false;
        let mut why: Vec<String> = Vec::new();

        if let Some(t) = &stem_hit {
            why.push(format!("имя файла похоже на майнер ({t})"));
            high = true;
        }
        if let Some((strong, t)) = &cmd_strong {
            why.push(format!("командная строка: «{t}»"));
            if *strong {
                high = true;
            }
        }
        if sus_dir {
            // «камуфляж»: svchost/update из temp — классика зловредов
            if CAMO_NAMES.iter().any(|c| stem == *c || stem.starts_with(&format!("{c}_"))) {
                why.push("маскируется под системный файл в папке Temp".into());
                high = true;
            } else if high {
                why.push("лежит в подозрительной папке (Temp/Downloads)".into());
            }
        }
        if cpu > 0.62 && !is_system_path {
            // доля всех ядер: на 8 ядрах майнер съедает 6-8 — это и ловим
            why.push(format!("грузит процессор ({}% всех ядер)", (cpu * 100.0).round() as u32));
            if !high && cpu > 0.9 {
                why.push("неизвестная программа занимает почти весь CPU".into());
            }
        }
        if why.is_empty() {
            continue;
        }
        // комбинируем: только CPU без других маркеров → не пугаем (игра/рендер/компилятор)
        let has_static = high || stem_hit.is_some() || matches!(cmd_strong, Some((true, _)));
        if !has_static && !(sus_dir && cpu > 0.6) {
            continue;
        }
        out.push(Threat {
            title: if high { "Майнер или зловред".into() } else { "Подозрительная программа".into() },
            where_: path.clone(),
            why: why.join("; "),
            high,
            pid,
            act: Act::File(PathBuf::from(&path)),
        });
    }

    scan_done("процессов", pids.len() as u64);
    // ---------- 2. автозагрузка: реестр и папки ----------
    scan_phase(2);
    let mut autoload_count = 0u64;
    for (machine, root) in [(true, HKEY_LOCAL_MACHINE), (false, HKEY_CURRENT_USER)] {
        for view in [0u32, KEY_WOW64_32KEY, KEY_WOW64_64KEY] {
            for sub in [
                r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run",
                r"SOFTWARE\Microsoft\Windows\CurrentVersion\RunOnce",
                r"SOFTWARE\Wow6432Node\Microsoft\Windows\CurrentVersion\Run",
            ] {
                let Some(key) = reg_open(root, sub, view) else { continue };
                enum_values(&key, &mut |vname, vdata| {
                    autoload_count += 1;
                    scan_now_add(1);
                    let l = vdata.to_lowercase();
                    let mut why: Vec<String> = Vec::new();
                    let mut high = false;
                    if let Some(t) = CMD_STRONG.iter().find(|t| l.contains(**t)) {
                        why.push(format!("команда автозагрузки: «{t}»"));
                        high = true;
                    }
                    if let Some(t) = MINER_TOKENS.iter().find(|t| l.contains(**t)) {
                        why.push(format!("путь похож на майнер ({t})"));
                        high = true;
                    }
                    if suspicious_dir(&vdata) && CAMO_NAMES.iter().any(|c| l.contains(c)) {
                        why.push("замаскированная программа из Temp в автозагрузке".into());
                        high = true;
                    }
                    if !why.is_empty() {
                        out.push(Threat {
                            title: "Подозрительная автозагрузка".into(),
                            where_: format!("HK{}\\{}  →  {vname}", if machine { "LM" } else { "CU" }, sub),
                            why: why.join("; "),
                            high,
                            pid: 0,
                            act: Act::RegValue { machine, subkey: sub.to_string(), value: vname },
                        });
                    }
                });
            }
        }
    }

    // ---------- 3. папки автозагрузки (в тот же счётчик) ----------
    let mut startup: Vec<PathBuf> = Vec::new();
    if let Some(p) = std::env::var_os("APPDATA") {
        startup.push(PathBuf::from(p).join(r"Microsoft\Windows\Start Menu\Programs\Startup"));
    }
    if let Some(p) = std::env::var_os("ProgramData") {
        startup.push(PathBuf::from(p).join(r"Microsoft\Windows\Start Menu\Programs\Startup"));
    }
    for dir in startup {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for entry in rd.flatten() {
            autoload_count += 1;
            scan_now_add(1);
            let path = entry.path();
            let l = path.to_string_lossy().to_lowercase();
            let why: Vec<String> = Vec::new();
            let mut why = why;
            let mut high = false;
            if let Some(t) = MINER_TOKENS.iter().find(|t| l.contains(**t)) {
                why.push(format!("имя похоже на майнер ({t})"));
                high = true;
            }
            if let Some(t) = CMD_STRONG.iter().find(|t| l.contains(**t)) {
                why.push(format!("команда: «{t}»"));
                high = true;
            }
            // неизвестный exe прямо в автозагрузке — хотя бы medium
            let ext_ok = ["exe", "bat", "cmd", "ps1", "vbs", "scr", "com", "lnk"]
                .iter()
                .any(|e| l.ends_with(&format!(".{e}")));
            if ext_ok && why.is_empty() {
                why.push("программа в автозагрузке — проверь, что она нужна".into());
            }
            if why.is_empty() {
                continue;
            }
            out.push(Threat {
                title: "Автозагрузка".into(),
                where_: path.to_string_lossy().into_owned(),
                why: why.join("; "),
                high,
                pid: 0,
                act: Act::File(path),
            });
        }
    }

    scan_done("записей автозагрузки", autoload_count);
    // ---------- 4. задания планировщика ----------
    scan_phase(3);
    let mut tasks_count = 0u64;
    if let Some(win) = std::env::var_os("WINDIR") {
        let tasks_root = PathBuf::from(win).join("System32").join("Tasks");
        let mut stack = vec![tasks_root.clone()];
        let mut depth_guard = 0usize;
        while let Some(dir) = stack.pop() {
            depth_guard += 1;
            if depth_guard > 4000 {
                break;
            }
            let Ok(rd) = std::fs::read_dir(&dir) else { continue };
            for entry in rd.flatten() {
                let path = entry.path();
                let ft = match entry.file_type() {
                    Ok(t) => t,
                    Err(_) => continue,
                };
                if ft.is_dir() {
                    stack.push(path);
                    continue;
                }
                // читаем XML задания (ограничим размер)
                tasks_count += 1;
                scan_now_add(1);
                let Ok(meta) = entry.metadata() else { continue };
                if meta.len() > 512 * 1024 {
                    continue;
                }
                let Ok(text) = std::fs::read_to_string(&path) else { continue };
                let l = text.to_lowercase();
                let mut why: Vec<String> = Vec::new();
                let mut high = false;
                if let Some(t) = CMD_STRONG.iter().find(|t| l.contains(**t)) {
                    why.push(format!("задание: «{t}»"));
                    high = true;
                }
                if let Some(t) = MINER_TOKENS.iter().find(|t| l.contains(**t)) {
                    why.push(format!("задание запускает майнер ({t})"));
                    high = true;
                }
                if (l.contains("powershell") || l.contains("pwsh")) && (l.contains("-enc") || l.contains("frombase64string") || l.contains("iex ")) {
                    why.push("задание запускает скрытый закодированный PowerShell".into());
                    high = true;
                }
                if suspicious_dir(&l) && (l.contains(".exe") || l.contains(".bat") || l.contains(".ps1")) {
                    why.push("задание запускает файл из Temp/Downloads".into());
                }
                if why.is_empty() {
                    continue;
                }
                let rel = path.strip_prefix(&tasks_root).map(|p| p.to_string_lossy().replace('\\', "\\")).unwrap_or_default();
                let task_name = format!("\\{}", rel);
                out.push(Threat {
                    title: "Подозрительное задание планировщика".into(),
                    where_: task_name.clone(),
                    why: why.join("; "),
                    high,
                    pid: 0,
                    act: Act::Task(task_name),
                });
            }
        }
    }

    scan_done("заданий планировщика", tasks_count);
    // ---------- 5. службы ----------
    scan_phase(4);
    let mut services_count = 0u64;
    for view in [0u32, KEY_WOW64_32KEY, KEY_WOW64_64KEY] {
        if let Some(key) = reg_open(HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Services", view) {
            for sub in reg_subkeys(&key) {
                services_count += 1;
                scan_now_add(1);
                let Some(sk) = reg_open(HKEY_LOCAL_MACHINE, &format!(r"SYSTEM\CurrentControlSet\Services\{sub}"), view) else { continue };
                let Some(img) = reg_string(sk.0, "ImagePath") else { continue };
                let l = img.to_lowercase();
                let mut why: Vec<String> = Vec::new();
                let mut high = false;
                if let Some(t) = MINER_TOKENS.iter().find(|t| l.contains(**t)) {
                    why.push(format!("служба запускает майнер ({t})"));
                    high = true;
                }
                if let Some(t) = CMD_STRONG.iter().find(|t| l.contains(**t)) {
                    why.push(format!("командная строка службы: «{t}»"));
                    high = true;
                }
                if suspicious_dir(&img) && CAMO_NAMES.iter().any(|c| l.contains(c)) {
                    why.push("служба-маскировщик из Temp".into());
                    high = true;
                }
                if why.is_empty() {
                    continue;
                }
                // путь к exe внутри строки (может быть с кавычками и аргументами)
                let exe_part = img.trim().trim_matches('"').split('"').next().unwrap_or(&img).to_string();
                let exe_part = if exe_part.contains(".exe") {
                    let e = exe_part.to_lowercase();
                    let idx = e.find(".exe").unwrap() + 4;
                    exe_part[..idx].to_string()
                } else {
                    exe_part
                };
                out.push(Threat {
                    title: "Подозрительная служба".into(),
                    where_: format!("{sub} → {img}"),
                    why: why.join("; "),
                    high,
                    pid: 0,
                    act: if suspicious_dir(&exe_part) || Path::new(&exe_part).exists() {
                        Act::File(PathBuf::from(&exe_part))
                    } else {
                        Act::Info(format!("Открой «Службы» (services.msc), найди службу «{sub}» и удали её или отключи. Файл уже не найден на диске."))
                    },
                });
            }
        }
    }

    scan_done("служб", services_count);
    // ---------- 6. сеть: соединения с пулами ----------
    scan_phase(5);
    let conns = tcp_connections();
    let conns_len = conns.len() as u64;
    scan_now_add(conns_len);
    for (pid, ip, port) in conns {
        if !MINER_PORTS.contains(&port) {
            continue;
        }
        let path = exe_path(pid).unwrap_or_default();
        let exe = exe_name(&path);
        if NET_WHITELIST.iter().any(|w| w.eq_ignore_ascii_case(&exe)) {
            continue;
        }
        let stem = name_stem(&path);
        let strong = miner_stem_hit(&stem).is_some();
        let act = if path.is_empty() {
            Act::Info(format!("Заверши процесс с pid {pid} (например, через «Диспетчер задач») и проверь, откуда он запущен."))
        } else {
            Act::File(PathBuf::from(&path))
        };
        out.push(Threat {
            title: "Соединение с майнинг-пулом".into(),
            where_: format!("{} → {ip}:{port} (pid {pid})", if exe.is_empty() { "неизвестный процесс".into() } else { exe }),
            why: format!("установленное соединение на порту {port}, типичном для майнинга{}", if strong { "; процесс похож на майнер" } else { "" }),
            high: strong,
            pid,
            act,
        });
    }

    scan_done("соединений", conns_len);
    // ---------- 7. то, что майнеры делают, чтобы их не нашли ----------
    scan_phase(6);
    let stealth = stealth_checks();
    let stealth_n = stealth.1;
    out.extend(stealth.0);
    scan_done("приёмов маскировки проверено", stealth_n);

    // ---------- 8. глубокий анализ файлов ----------
    scan_phase(7);
    scan_deep(&mut out);

    // ---------- итог: сортировка и дедупликация по пути ----------
    out.sort_by(|a, b| b.high.cmp(&a.high));
    let mut seen = std::collections::HashSet::new();
    out.retain(|t| seen.insert(format!("{}|{}", t.title, t.where_)));
    SCAN_ELAPSED_MS.store(started.elapsed().as_millis() as u64, Relaxed);
    SCANNING.store(false, Relaxed);
    SCAN_PHASE.store(0, Relaxed);
    out
}

/// Глубокий анализ: обходим Temp / Downloads / Рабочий стол (и папку Temp Windows),
/// смотрим имена файлов и, если файл небольшой, его содержимое на код майнера.
fn scan_deep(out: &mut Vec<Threat>) {
    const CAP: u64 = 6000;
    const MAX_READ: u64 = 8 * 1024 * 1024; // содержимое читаем только у файлов до 8 МБ
    let mut roots: Vec<PathBuf> = Vec::new();
    for var in ["TEMP", "LOCALAPPDATA", "USERPROFILE", "PUBLIC"] {
        if let Some(v) = std::env::var_os(var) {
            let p = PathBuf::from(v);
            match var {
                "TEMP" | "LOCALAPPDATA" => roots.push(p.join("Temp")),
                "USERPROFILE" => {
                    roots.push(p.join("Downloads"));
                    roots.push(p.join("Desktop"));
                }
                "PUBLIC" => roots.push(p.join("Downloads")),
                _ => {}
            }
        }
    }
    if let Some(w) = std::env::var_os("WINDIR") {
        roots.push(PathBuf::from(w).join("Temp"));
    }
    let me = std::env::current_exe().ok().map(|p| p.to_string_lossy().to_lowercase());
    let markers: &[&str] = &[
        "stratum+tcp", "stratum+ssl", "stratum+tls", "xmr-stak", "xmrig", "cryptonight", "randomx",
        "moneroocean", "supportxmr", "minexmr", "nicehash", "coinhive", "ethermine", "nanopool", "2miners",
        "f2pool", "zpool", "xmrpool", "--donate-level", "--cpu-max-threads-hint", "-a randomx",
    ];
    let exec_ext = ["exe", "bat", "cmd", "ps1", "vbs", "js", "scr", "com", "wsf", "hta"];
    let mut files = 0u64;
    let mut stack: Vec<(PathBuf, u32)> = roots.into_iter().map(|r| (r, 0u32)).collect();
    let mut seen_dirs = std::collections::HashSet::new();
    while let Some((dir, depth)) = stack.pop() {
        if files >= CAP {
            break;
        }
        if depth > 3 {
            continue;
        }
        let key = dir.to_string_lossy().to_lowercase();
        if !seen_dirs.insert(key) {
            continue;
        }
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for entry in rd.flatten() {
            if files >= CAP {
                break;
            }
            let path = entry.path();
            let Ok(ft) = entry.file_type() else { continue };
            if ft.is_dir() {
                let name = entry.file_name().to_string_lossy().to_lowercase();
                if name.starts_with('.') || matches!(name.as_str(), "node_modules" | "windows" | "system32" | ".git" | "cache" | "caches") {
                    continue;
                }
                stack.push((path, depth + 1));
                continue;
            }
            files += 1;
            scan_now_add(1);
            let name = path.file_name().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
            let stem = Path::new(&name).file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_else(|| name.clone());
            let ext = Path::new(&name).extension().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
            let is_exec = exec_ext.contains(&ext.as_str());
            // 1) имя файла: известные майнеры
            if let Some(t) = miner_stem_hit(&stem) {
                out.push(Threat {
                    title: "Файл похож на майнер".into(),
                    where_: path.to_string_lossy().into_owned(),
                    why: format!("имя файла совпало с известным майнером ({t})"),
                    high: true,
                    pid: 0,
                    act: Act::File(path.clone()),
                });
                continue;
            }
            if !is_exec {
                continue;
            }
            let in_temp = suspicious_dir(&path.to_string_lossy());
            // «svchost.exe»/«update.exe» из Temp — типичная маскировка
            if in_temp && CAMO_NAMES.iter().any(|c| stem == *c || stem.starts_with(&format!("{c}_")) || stem.starts_with(&format!("{c}-"))) {
                out.push(Threat {
                    title: "Файл маскируется под системный".into(),
                    where_: path.to_string_lossy().into_owned(),
                    why: "обычный exe с системным именем лежит во временной папке — так прячут майнера".into(),
                    high: true,
                    pid: 0,
                    act: Act::File(path.clone()),
                });
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            if meta.len() > MAX_READ {
                continue; // по имени уже проверили — большое содержимое не читаем
            }
            if Some(path.to_string_lossy().to_lowercase()) == me {
                continue; // саму программу не пугаем
            }
            // 2) содержимое: код майнера / скрытый скрипт
            let Ok(bytes) = std::fs::read(&path) else { continue };
            let l = String::from_utf8_lossy(&bytes).to_lowercase();
            if let Some(m) = markers.iter().find(|m| l.contains(**m)) {
                out.push(Threat {
                    title: "В файле найден код майнера".into(),
                    where_: path.to_string_lossy().into_owned(),
                    why: format!("внутри файла встретился «{m}» — так подключаются к майнинг-пулу"),
                    high: true,
                    pid: 0,
                    act: Act::File(path.clone()),
                });
                continue;
            }
            if matches!(ext.as_str(), "ps1" | "bat" | "cmd" | "vbs" | "js" | "hta" | "wsf")
                && (l.contains("frombase64string") || l.contains("-enc ") || l.contains("-encodedcommand"))
                && (l.contains("invoke-expression") || l.contains(" iex ") || l.contains("iex(") || l.contains("iex ("))
            {
                out.push(Threat {
                    title: "Скрытый закодированный скрипт".into(),
                    where_: path.to_string_lossy().into_owned(),
                    why: "скрипт расшифровывает и сразу запускает себя (base64 + IEX) — классика загрузчиков майнеров".into(),
                    high: in_temp,
                    pid: 0,
                    act: Act::File(path.clone()),
                });
            }
        }
    }
    scan_done("файлов проверено", files);
}

fn cpu_times_all(pids: &[u32]) -> std::collections::HashMap<u32, (u64, u64)> {
    let mut m = std::collections::HashMap::with_capacity(pids.len());
    for &pid in pids {
        if let Some(t) = cpu_times(pid) {
            m.insert(pid, t);
        }
    }
    m
}

/// Перебор ЗНАЧЕНИЙ подключа (не подключи!): callback получает (имя, данные как строка).
fn enum_values(hk: &RegKey, cb: &mut dyn FnMut(String, String)) {
    for i in 0..4096u32 {
        let mut name = [0u16; 256];
        let mut name_len = name.len() as u32;
        let mut ty: u32 = 0;
        let mut buf = vec![0u8; 4096];
        let mut size: u32 = buf.len() as u32;
        let r = unsafe { RegEnumValueW(hk.0, i, name.as_mut_ptr(), &mut name_len, std::ptr::null_mut(), &mut ty, buf.as_mut_ptr(), &mut size) };
        if r == ERROR_NO_MORE_ITEMS {
            break;
        }
        if r != 0 {
            if r == 234 {
                continue; // ERROR_MORE_DATA — просто пропускаем огромное значение
            }
            break;
        }
        let vname = String::from_utf16_lossy(&name[..(name_len as usize).min(name.len())]);
        let s = match ty {
            REG_SZ | REG_EXPAND_SZ => {
                let u16s: Vec<u16> = buf[..size as usize].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                let raw = from_wide(&u16s);
                if ty == REG_EXPAND_SZ { expand_env(&raw) } else { raw }
            }
            REG_MULTI_SZ => {
                let u16s: Vec<u16> = buf[..size as usize].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                from_wide(&u16s)
            }
            _ => format!("<тип {ty}>"),
        };
        cb(vname, s);
    }
}

// ---------------- карантин ----------------

fn quarantine_dir() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA")?;
    Some(PathBuf::from(base).join("AutoClicker").join("Quarantine"))
}

fn quarantine_log() -> Option<PathBuf> {
    quarantine_dir().map(|d| d.join("quarantine.log"))
}

fn log_line(action: &str, orig: &str, why: &str) {
    if let Some(p) = quarantine_log() {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) {
            use std::io::Write;
            let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            let clean = |s: &str| s.replace(['\t', '\n', '\r'], " ");
            let _ = writeln!(f, "{ts}\t{action}\t{}\t{}", clean(orig), clean(why));
        }
    }
}

pub fn quarantine_count() -> usize {
    let Some(p) = quarantine_log() else { return 0 };
    std::fs::read_to_string(p).map(|s| s.lines().filter(|l| !l.trim().is_empty()).count()).unwrap_or(0)
}

fn sanitize_file_name(s: &str) -> String {
    s.chars().map(|c| if c.is_alphanumeric() || c == '.' || c == '-' || c == '_' { c } else { '_' }).collect()
}

/// Удалить угрозу: убить процесс → переместить в карантин. Возвращает текст результата.
pub fn quarantine(t: &Threat) -> Result<String, String> {
    match &t.act {
        Act::File(path) => {
            // 1) убить процесс(ы) с этим путём
            if t.pid != 0 {
                unsafe {
                    let h = OpenProcess(PROCESS_TERMINATE, 0, t.pid);
                    if !h.is_null() {
                        TerminateProcess(h, 1);
                        CloseHandle(h);
                    }
                }
            } else if path.exists() {
                // на всякий случай ищем процессы с этим exe и убиваем
                for pid in snapshot_pids() {
                    if let Some(p) = exe_path(pid) {
                        if PathBuf::from(&p) == *path {
                            unsafe {
                                let h = OpenProcess(PROCESS_TERMINATE, 0, pid);
                                if !h.is_null() {
                                    TerminateProcess(h, 1);
                                    CloseHandle(h);
                                }
                            }
                        }
                    }
                }
            }
            // 2) переместить в карантин
            if !path.exists() {
                return Err("файл уже не найден (возможно, уже удалён)".into());
            }
            let Some(dir) = quarantine_dir() else { return Err("не удалось создать папку карантина".into()) };
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            let fname = path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "file.bin".into());
            let dest = dir.join(format!("{ts}_{}", sanitize_file_name(&fname)));
            match move_file(path, &dest) {
                Ok(()) => {
                    log_line("move", &path.to_string_lossy(), &t.why);
                    Ok(format!("«{}» перемещён в карантин", fname))
                }
                Err(e) => Err(format!("не удалось переместить файл: {e} (запущен? закрой его и повтори)")),
            }
        }
        Act::RegValue { machine, subkey, value } => {
            let root = if *machine { HKEY_LOCAL_MACHINE } else { HKEY_CURRENT_USER };
            let sub = wide(subkey);
            let v = wide(value);
            let mut out: Hkey = std::ptr::null_mut();
            let access = 0x0002_0002u32; // KEY_SET_VALUE | KEY_QUERY_VALUE
            let r = unsafe { RegOpenKeyExW(root, sub.as_ptr(), 0, access, &mut out) };
            if r != 0 {
                return Err("нет доступа к разделу реестра (могут понадобиться права администратора)".into());
            }
            let res = unsafe { RegDeleteValueW(out, v.as_ptr()) };
            unsafe { RegCloseKey(out) };
            if res == 0 {
                log_line("reg", &format!("HK{}\\{subkey} → {value}", if *machine { "LM" } else { "CU" }), &t.why);
                Ok(format!("запись автозагрузки «{value}» удалена"))
            } else {
                Err("не удалось удалить запись (могут понадобиться права администратора)".into())
            }
        }
        Act::Task(name) => {
            use std::os::windows::process::CommandExt;
            let r = std::process::Command::new("schtasks").args(["/Delete", "/TN", name, "/F"]).creation_flags(0x0800_0000).output();
            match r {
                Ok(o) if o.status.success() => {
                    log_line("task", name, &t.why);
                    Ok(format!("задание «{name}» удалено"))
                }
                Ok(o) => Err(format!("schtasks: {}", String::from_utf8_lossy(&o.stderr).trim().replace(['\r', '\n'], " "))),
                Err(e) => Err(format!("schtasks не запустился: {e}")),
            }
        }
        Act::Info(msg) => Err(msg.clone()),
        Act::Elevated(_) => Err("нужны права администратора".into()),
    }
}

/// Переместить файл (с откатом на копирование между дисками).
fn move_file(from: &Path, to: &Path) -> std::io::Result<()> {
    match std::fs::rename(from, to) {
        Ok(()) => Ok(()),
        Err(_) => {
            std::fs::copy(from, to)?;
            std::fs::remove_file(from)
        }
    }
}

pub struct QuarantineItem {
    pub file: PathBuf,
    pub orig: String,
    pub why: String,
}

pub fn quarantine_list() -> Vec<QuarantineItem> {
    let mut out = Vec::new();
    let Some(p) = quarantine_log() else { return out };
    let Ok(text) = std::fs::read_to_string(&p) else { return out };
    let dir = quarantine_dir().unwrap_or_default();
    for line in text.lines() {
        let mut it = line.split('\t');
        let (_, action, orig, why) = match (it.next(), it.next(), it.next(), it.next()) {
            (Some(a), Some(b), Some(c), Some(d)) => (a, b, c, d),
            _ => continue,
        };
        if action != "move" {
            continue;
        }
        // имя файла в карантине — префикс ts_ + имя; восстановить напрямую его не можем по логу,
        // поэтому ищем файл, чьё имя заканчивается на sanitized-имя оригинала
        let orig_name = orig.rsplit(['\\', '/']).next().unwrap_or(orig);
        let suffix = sanitize_file_name(orig_name);
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for entry in rd.flatten() {
                let n = entry.file_name().to_string_lossy().into_owned();
                if n.ends_with(&suffix) {
                    out.push(QuarantineItem { file: entry.path(), orig: orig.to_string(), why: why.to_string() });
                }
            }
        }
    }
    out
}

/// Вернуть всё из карантина на место. Возвращает (вернулось, не вышло).
pub fn restore_all() -> (u32, u32) {
    let mut ok = 0u32;
    let mut fail = 0u32;
    for item in quarantine_list() {
        let orig = PathBuf::from(&item.orig);
        if let Some(parent) = orig.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        match move_file(&item.file, &orig) {
            Ok(()) => ok += 1,
            Err(_) => fail += 1,
        }
    }
    // очищаем лог по тем, что вернули (если всё вернулось — удаляем записи)
    if fail == 0 {
        if let Some(p) = quarantine_log() {
            let _ = std::fs::remove_file(p);
        }
    }
    (ok, fail)
}

/// Полностью очистить карантин (файлы удаляются безвозвратно).
pub fn purge() -> u32 {
    let mut n = 0u32;
    if let Some(dir) = quarantine_dir() {
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for entry in rd.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name == "quarantine.log" {
                    continue;
                }
                if std::fs::remove_file(entry.path()).is_ok() {
                    n += 1;
                }
            }
        }
        let _ = std::fs::remove_file(dir.join("quarantine.log"));
    }
    n
}

// ---------------- установленные программы ----------------

/// Пробежаться по разделам Uninstall и собрать список программ.
pub fn installed_apps() -> Vec<InstalledApp> {
    let mut out: Vec<InstalledApp> = Vec::new();
    let roots: [(Hkey, bool); 2] = [(HKEY_LOCAL_MACHINE, true), (HKEY_CURRENT_USER, false)];
    let _ = roots; // машина: 64- и 32-битные представления; пользователь: обычное
    let passes: Vec<(Hkey, u32)> = vec![
        (HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY),
        (HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY),
        (HKEY_LOCAL_MACHINE, 0),
        (HKEY_CURRENT_USER, 0),
    ];
    for (root, view) in passes {
        for sub in [r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall", r"SOFTWARE\Wow6432Node\Microsoft\Windows\CurrentVersion\Uninstall"] {
            let Some(key) = reg_open(root, sub, view) else { continue };
            for sk_name in reg_subkeys(&key) {
                let Some(sk) = reg_open(root, &format!("{sub}\\{sk_name}"), view) else { continue };
                let Some(name) = reg_string(sk.0, "DisplayName").map(|s| s.trim().to_string()) else { continue };
                if name.is_empty() {
                    continue;
                }
                // системные компоненты и «родители» — пропускаем
                if reg_dword(sk.0, "SystemComponent") == Some(1) {
                    continue;
                }
                if reg_string(sk.0, "ParentKeyName").is_some() {
                    continue;
                }
                let publisher = reg_string(sk.0, "Publisher").unwrap_or_default();
                let version = reg_string(sk.0, "DisplayVersion").unwrap_or_default();
                let size_kb = reg_dword(sk.0, "EstimatedSize").map(|v| v as u64).unwrap_or(0);
                let quiet_s = reg_string(sk.0, "QuietUninstallString").unwrap_or_default();
                let normal_s = reg_string(sk.0, "UninstallString").unwrap_or_default();
                let (uninstall, quiet) = if !quiet_s.trim().is_empty() {
                    (quiet_s, true)
                } else {
                    (normal_s, false)
                };
                if uninstall.trim().is_empty() {
                    continue;
                }
                out.push(InstalledApp { name, publisher: publisher.trim().to_string(), version: version.trim().to_string(), size_kb, uninstall, quiet });
            }
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out.dedup_by(|a, b| a.name.eq_ignore_ascii_case(&b.name) && a.version == b.version);
    out
}

/// Разобрать UninstallString на (программа, аргументы).
fn parse_uninstall(s: &str) -> (String, String) {
    let s = s.trim();
    // в кавычках: "C:\path\uninstall.exe" /S
    if let Some(rest) = s.strip_prefix('"') {
        if let Some(end) = rest.find('"') {
            return (rest[..end].to_string(), rest[end + 1..].trim().to_string());
        }
    }
    let l = s.to_lowercase();
    // msiexec с GUID
    if l.starts_with("msiexec") {
        if let Some(g0) = s.find('{') {
            if let Some(g1) = s[g0..].find('}') {
                let code = &s[g0..g0 + g1 + 1];
                return ("msiexec.exe".to_string(), format!("/x {code} /passive"));
            }
        }
        return ("msiexec.exe".to_string(), s[l.find("msiexec").unwrap_or(0)..].trim().to_string());
    }
    for ext in [".exe", ".msi", ".bat", ".com", ".cmd"] {
        if let Some(i) = l.find(ext) {
            return (s[..i + ext.len()].trim_matches('"').to_string(), s[i + ext.len()..].trim().to_string());
        }
    }
    (s.to_string(), String::new())
}

/// Запустить удаление программы. Откроется штатный мастер удаления.
pub fn uninstall_app(app: &InstalledApp) -> Result<(), String> {
    let (file, args) = parse_uninstall(&app.uninstall);
    if file.is_empty() {
        return Err("строка удаления пуста".into());
    }
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    let op = wide("open");
    let f = wide(&file);
    let a = wide(&args);
    let r = unsafe { ShellExecuteW(std::ptr::null_mut(), op.as_ptr(), f.as_ptr(), a.as_ptr(), std::ptr::null(), 1 /* SW_SHOWNORMAL */) } as isize;
    if r <= 32 {
        Err(format!("не удалось запустить удаление (код {r}). Открой «Параметры → Приложения»"))
    } else {
        Ok(())
    }
}

/// Человеческая строка размера: «512 МБ».
pub fn human_size(kb: u64) -> String {
    if kb == 0 {
        return String::new();
    }
    if kb >= 1024 * 1024 {
        format!("{:.1} ГБ", kb as f64 / 1048576.0).replace('.', ",")
    } else if kb >= 1024 {
        format!("{} МБ", kb / 1024)
    } else {
        format!("{kb} КБ")
    }
}

// ---------------- приёмы маскировки майнеров ----------------

/// Сайты антивирусов и обновлений: майнеры часто «отрезают» их через файл hosts.
const AV_SITES: &[&str] = &[
    "kaspersky", "drweb", "eset", "avast", "avg.com", "malwarebytes", "bitdefender", "norton", "mcafee", "virustotal",
    "avira", "sophos", "360totalsecurity", "hitmanpro", "emsisoft", "f-secure", "trendmicro", "comodo", "zemana",
    "adwcleaner", "cureit", "windowsupdate", "update.microsoft", "wdcp.microsoft", "definitionupdates", "esetnod32",
    "safezone.cc", "anti-malware", "kaspersky-labs", "kvrt",
];

/// Программы, которые майнер не даёт открыть (подставляет «отладчик» в IFEO): диспетчер задач и т. п.
const WATCH_TOOLS: &[&str] = &[
    "taskmgr.exe", "procexp.exe", "procexp64.exe", "processhacker.exe", "systeminformer.exe", "perfmon.exe",
    "resmon.exe", "mbam.exe", "mbamtray.exe", "msmpeng.exe", "mrt.exe", "cureit.exe", "kvrt.exe", "adwcleaner.exe",
    "autoruns.exe", "autoruns64.exe", "tcpview.exe", "regedit.exe", "cmd.exe", "powershell.exe", "msconfig.exe",
];

fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

pub fn stealth_checks() -> (Vec<Threat>, u64) {
    let mut checks = 0u64;
    let mut out: Vec<Threat> = Vec::new();

    // hosts: строки, которые отправляют сайты антивирусов «в никуда»
    checks += 1;
    if let Some(win) = std::env::var_os("WINDIR") {
        let hosts = PathBuf::from(win).join(r"System32\drivers\etc\hosts");
        if let Ok(text) = std::fs::read(&hosts) {
            let text = String::from_utf8_lossy(&text);
            let mut bad: Vec<String> = Vec::new();
            for line in text.lines() {
                let l = line.trim().to_lowercase();
                if l.is_empty() || l.starts_with('#') {
                    continue;
                }
                if let Some(site) = AV_SITES.iter().find(|k| l.contains(**k)) {
                    if !bad.iter().any(|b| b.as_str() == *site) {
                        bad.push(site.to_string());
                    }
                }
            }
            if !bad.is_empty() {
                let pat = bad.iter().map(|b| b.replace('.', "\\.")).collect::<Vec<_>>().join("|");
                let script = format!(
                    "$p=Join-Path $env:windir 'System32\\drivers\\etc\\hosts'\n\
                     Copy-Item -LiteralPath $p -Destination ($p+'.autoclicker.bak') -Force\n\
                     $keep=Get-Content -LiteralPath $p | Where-Object {{ $_ -match '^\\s*#' -or $_ -notmatch {} }}\n\
                     Set-Content -LiteralPath $p -Value $keep -Encoding ASCII\nipconfig /flushdns | Out-Null",
                    ps_quote(&pat)
                );
                out.push(Threat {
                    title: "Файл hosts блокирует антивирусы".into(),
                    where_: hosts.to_string_lossy().into_owned(),
                    why: format!("закрыт доступ к сайтам: {} — так делают майнеры, чтобы антивирус не обновился", bad.join(", ")),
                    high: true,
                    pid: 0,
                    act: Act::Elevated(script),
                });
            }
        }
    }

    // IFEO: «отладчик» вместо диспетчера задач и антивирусных утилит
    checks += 1;
    for view in [0u32, KEY_WOW64_64KEY] {
        let base = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options";
        let Some(key) = reg_open(HKEY_LOCAL_MACHINE, base, view) else { continue };
        for sub in reg_subkeys(&key) {
            let Some(sk) = reg_open(HKEY_LOCAL_MACHINE, &format!(r"{base}\{sub}"), view) else { continue };
            let Some(dbg) = reg_string(sk.0, "Debugger") else { continue };
            let low = sub.to_lowercase();
            let dl = dbg.to_lowercase();
            // отладчики для разработчиков — не трогаем
            if dl.contains("vsjitdebugger") || dl.contains("windbg") || dl.contains("devenv") {
                continue;
            }
            let tool = WATCH_TOOLS.contains(&low.as_str());
            // Process Explorer честно «заменяет» диспетчер задач — это нормально
            if low == "taskmgr.exe" && (dl.contains("procexp") || dl.contains("systeminformer") || dl.contains("processhacker")) {
                continue;
            }
            out.push(Threat {
                title: if tool { "Диспетчер задач / антивирус подменён".into() } else { "Подмена запуска программы".into() },
                where_: format!("{sub} → {dbg}"),
                why: if tool {
                    "вместо программы запускается другая — майнеры так прячутся от диспетчера задач".into()
                } else {
                    "при запуске этой программы Windows запускает другую (IFEO Debugger)".into()
                },
                high: tool,
                pid: 0,
                act: Act::Elevated(format!(
                    "Remove-ItemProperty -LiteralPath {} -Name Debugger -Force",
                    ps_quote(&format!(r"HKLM:\{base}\{sub}"))
                )),
            });
        }
    }

    // Защитник Windows выключен политикой
    checks += 1;
    let pol = r"SOFTWARE\Policies\Microsoft\Windows Defender";
    let mut off: Vec<&str> = Vec::new();
    if let Some(k) = reg_open(HKEY_LOCAL_MACHINE, pol, 0) {
        if reg_dword(k.0, "DisableAntiSpyware") == Some(1) {
            off.push("DisableAntiSpyware");
        }
    }
    if let Some(k) = reg_open(HKEY_LOCAL_MACHINE, &format!(r"{pol}\Real-Time Protection"), 0) {
        if reg_dword(k.0, "DisableRealtimeMonitoring") == Some(1) {
            off.push("DisableRealtimeMonitoring");
        }
    }
    if !off.is_empty() {
        out.push(Threat {
            title: "Защитник Windows выключен политикой".into(),
            where_: format!("HKLM\\{pol}"),
            why: "кто-то запретил встроенный антивирус через реестр — частый приём майнеров (если стоит другой антивирус — это может быть он)".into(),
            high: false,
            pid: 0,
            act: Act::Elevated(format!(
                "Remove-ItemProperty -LiteralPath {} -Name DisableAntiSpyware -Force\nRemove-ItemProperty -LiteralPath {} -Name DisableRealtimeMonitoring -Force",
                ps_quote(&format!(r"HKLM:\{pol}")),
                ps_quote(&format!(r"HKLM:\{pol}\Real-Time Protection"))
            )),
        });
    }

    // исключения Защитника (если Windows даёт их прочитать): целый диск, Temp, AppData…
    checks += 1;
    for (sub, kind) in [("Paths", "ExclusionPath"), ("Processes", "ExclusionProcess")] {
        let path = format!(r"SOFTWARE\Microsoft\Windows Defender\Exclusions\{sub}");
        let Some(k) = reg_open(HKEY_LOCAL_MACHINE, &path, 0) else { continue };
        enum_values(&k, &mut |name, _| {
            let l = name.to_lowercase();
            let whole_drive = l.len() <= 3 && l.chars().nth(1) == Some(':');
            let sus = whole_drive
                || suspicious_dir(&format!("{l}\\"))
                || l.ends_with("\\appdata")
                || l.ends_with("\\programdata")
                || l.ends_with("\\windows")
                || miner_stem_hit(&l).is_some();
            if sus {
                out.push(Threat {
                    title: "Исключение в Защитнике Windows".into(),
                    where_: name.clone(),
                    why: if whole_drive {
                        "Защитнику запрещено проверять целый диск — так майнеры прячутся".into()
                    } else {
                        "Защитнику запрещено проверять подозрительную папку/программу".into()
                    },
                    high: whole_drive || miner_stem_hit(&l).is_some(),
                    pid: 0,
                    act: Act::Elevated(format!("Remove-MpPreference -{kind} {}", ps_quote(&name))),
                });
            }
        });
    }
    // Winlogon: подменён «Shell» или «Userinit» — майнер стартует при каждом входе в систему
    checks += 1;
    let wl = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon";
    if let Some(k) = reg_open(HKEY_LOCAL_MACHINE, wl, 0) {
        if let Some(shell) = reg_string(k.0, "Shell") {
            let l = shell.trim().trim_matches('"').to_lowercase();
            let ok = l == "explorer.exe" || l.ends_with("\\explorer.exe");
            if !ok {
                out.push(Threat {
                    title: "Оболочка Windows подменена".into(),
                    where_: format!("{wl} → Shell = {shell}"),
                    why: "вместо Проводника при входе запускается другая программа — классический приём угонщиков и майнеров".into(),
                    high: true,
                    pid: 0,
                    act: Act::Elevated(format!(
                        "Set-ItemProperty -LiteralPath {} -Name Shell -Value 'explorer.exe'",
                        ps_quote(&format!(r"HKLM:\{wl}"))
                    )),
                });
            }
        }
        if let Some(ui) = reg_string(k.0, "Userinit") {
            let l = ui.to_lowercase();
            let all_ok = l.split(',').map(|p| p.trim()).all(|p| p.is_empty() || p.ends_with("userinit.exe"));
            if !all_ok {
                out.push(Threat {
                    title: "Вход в Windows подменён".into(),
                    where_: format!("{wl} → Userinit = {ui}"),
                    why: "при каждом входе запускается лишняя программа, замаскированная под userinit.exe".into(),
                    high: true,
                    pid: 0,
                    act: Act::Elevated(format!(
                        "Set-ItemProperty -LiteralPath {} -Name Userinit -Value 'C:\\Windows\\system32\\userinit.exe,'",
                        ps_quote(&format!(r"HKLM:\{wl}"))
                    )),
                });
            }
        }
    }
    (out, checks)
}

/// Результат проверки Защитником Windows (из фонового потока).
pub static DEFENDER_BUSY: AtomicBool = AtomicBool::new(false);

/// Быстрая проверка встроенным Защитником Windows (несколько минут). Ok(true) — нашёл угрозы.
pub fn defender_quick_scan() -> Result<bool, String> {
    use std::os::windows::process::CommandExt;
    let pf = std::env::var_os("ProgramFiles").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Program Files"));
    let exe = pf.join(r"Windows Defender\MpCmdRun.exe");
    if !exe.exists() {
        return Err("Защитник Windows не найден (наверное, стоит другой антивирус — проверь им)".into());
    }
    DEFENDER_BUSY.store(true, Relaxed);
    let r = std::process::Command::new(&exe).args(["-Scan", "-ScanType", "1"]).creation_flags(0x0800_0000).output();
    DEFENDER_BUSY.store(false, Relaxed);
    match r {
        Ok(o) => match o.status.code() {
            Some(0) => Ok(false),
            Some(2) => Ok(true),
            Some(c) => Err(format!("Защитник ответил кодом {c} — возможно, он выключен или работает другой антивирус")),
            None => Err("проверка прервана".into()),
        },
        Err(e) => Err(format!("не запустился: {e}")),
    }
}
