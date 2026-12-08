//! «Место на диске»: сколько свободно на дисках, что можно почистить без вреда (кэш, временные
//! файлы, отчёты об ошибках, скачанные обновления…), что занимает место, и перенос папок
//! (Загрузки, Видео, Документы… и записи программы) на другой диск — так же, как это делает
//! Проводник в «Свойства → Расположение → Переместить».
//!
//! Твои файлы программа не удаляет: только мусор, который программы и Windows создадут заново.

use std::io::{Read, Write};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
fn wide_p(p: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    p.as_os_str().encode_wide().chain(std::iter::once(0)).collect()
}

const GB: f64 = 1_073_741_824.0;
const MB: u64 = 1_048_576;

/// «1,2 ГБ», «340 МБ»
pub fn size_text(b: u64) -> String {
    let g = b as f64 / GB;
    if g >= 100.0 {
        format!("{g:.0} ГБ")
    } else if g >= 0.95 {
        format!("{g:.1} ГБ").replace('.', ",")
    } else if b >= MB {
        format!("{} МБ", b / MB)
    } else if b > 0 {
        "< 1 МБ".into()
    } else {
        "0 МБ".into()
    }
}

// ---------------- диски ----------------

#[derive(Clone)]
pub struct Drive {
    pub letter: char,
    pub label: String,
    pub free: u64,
    pub total: u64,
}

/// Свободно и всего на диске, где лежит `p` (папки может ещё не быть — берём ближайшую существующую).
pub fn free_space(p: &Path) -> Option<(u64, u64)> {
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let mut q = p.to_path_buf();
    while !q.exists() {
        if !q.pop() {
            break;
        }
    }
    let w = wide_p(&q);
    let (mut avail, mut total, mut free) = (0u64, 0u64, 0u64);
    let ok = unsafe { GetDiskFreeSpaceExW(w.as_ptr(), &mut avail, &mut total, &mut free) };
    (ok != 0 && total > 0).then_some((avail, total))
}

/// Буква системного диска (обычно C).
pub fn system_letter() -> char {
    std::env::var("SystemDrive").ok().and_then(|s| s.chars().next()).unwrap_or('C').to_ascii_uppercase()
}

/// Буква диска пути («C:\…» → 'C').
pub fn drive_of(p: &Path) -> Option<char> {
    let s = p.to_string_lossy();
    let s = s.strip_prefix(r"\\?\").unwrap_or(&s);
    let mut it = s.chars();
    match (it.next(), it.next()) {
        (Some(c), Some(':')) if c.is_ascii_alphabetic() => Some(c.to_ascii_uppercase()),
        _ => None,
    }
}

fn read_drives() -> Vec<Drive> {
    use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW};
    let mask = unsafe { GetLogicalDrives() };
    let mut v = Vec::new();
    for i in 0..26u32 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let letter = (b'A' + i as u8) as char;
        let root = format!("{letter}:\\");
        let w = wide(&root);
        // только встроенные диски (не флешки, не сеть, не DVD)
        if unsafe { GetDriveTypeW(w.as_ptr()) } != 3 {
            continue;
        }
        let Some((free, total)) = free_space(Path::new(&root)) else { continue };
        let mut name = [0u16; 128];
        let ok = unsafe {
            GetVolumeInformationW(
                w.as_ptr(),
                name.as_mut_ptr(),
                name.len() as u32,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                0,
            )
        };
        let label = if ok != 0 {
            String::from_utf16_lossy(&name[..name.iter().position(|&c| c == 0).unwrap_or(0)])
        } else {
            String::new()
        };
        v.push(Drive { letter, label, free, total });
    }
    v
}

static DRIVES: Mutex<Vec<Drive>> = Mutex::new(Vec::new());

/// Обновить список дисков (раз в несколько секунд, пока открыта вкладка).
pub fn refresh_drives() {
    let v = read_drives();
    if let Ok(mut g) = DRIVES.lock() {
        *g = v;
    }
}

/// Диски (последний замер; пусто — ещё не мерили).
pub fn drives() -> Vec<Drive> {
    let v = DRIVES.lock().map(|g| g.clone()).unwrap_or_default();
    if v.is_empty() {
        refresh_drives();
        return DRIVES.lock().map(|g| g.clone()).unwrap_or_default();
    }
    v
}

/// Другой встроенный диск с самым большим запасом места (куда переносить), кроме `not`.
pub fn other_drive(not: char) -> Option<Drive> {
    drives().into_iter().filter(|d| d.letter != not && d.free > 2 * (GB as u64)).max_by_key(|d| d.free)
}

// ---------------- папки пользователя (Known Folders) ----------------

pub const KF_NAMES: [&str; 6] = ["Рабочий стол", "Загрузки", "Документы", "Видео", "Изображения", "Музыка"];
pub const KF_VIDEOS: usize = 3;

fn kf_guid(i: usize) -> windows_sys::core::GUID {
    use windows_sys::Win32::UI::Shell::{
        FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music, FOLDERID_Pictures, FOLDERID_Videos,
    };
    [FOLDERID_Desktop, FOLDERID_Downloads, FOLDERID_Documents, FOLDERID_Videos, FOLDERID_Pictures, FOLDERID_Music][i]
}

/// Где сейчас лежит папка пользователя (после переноса — уже на другом диске).
pub fn known_path(i: usize) -> Option<PathBuf> {
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::SHGetKnownFolderPath;
    let g = kf_guid(i);
    let mut p: windows_sys::core::PWSTR = std::ptr::null_mut();
    let hr = unsafe { SHGetKnownFolderPath(&g, 0, std::ptr::null_mut(), &mut p) };
    if p.is_null() {
        return None;
    }
    let s = unsafe {
        let len = (0..).take_while(|&k| *p.add(k) != 0).count();
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
        CoTaskMemFree(p as *const _);
        s
    };
    (hr >= 0 && !s.is_empty()).then(|| PathBuf::from(s))
}

fn set_known_path(i: usize, p: &Path) -> bool {
    use windows_sys::Win32::UI::Shell::SHSetKnownFolderPath;
    let g = kf_guid(i);
    let w = wide_p(p);
    unsafe { SHSetKnownFolderPath(&g, 0, std::ptr::null_mut(), w.as_ptr()) >= 0 }
}

// ---------------- размеры ----------------

/// облачные файлы OneDrive «только в сети» и прочие заглушки — места на диске не занимают
fn is_placeholder(attr: u32) -> bool {
    attr & (0x1000 | 0x4_0000 | 0x40_0000) != 0
}

/// Сколько весит папка со всем содержимым (ярлыки-ссылки на другие папки не считаем).
fn tree_size(p: &Path) -> u64 {
    let mut total = 0u64;
    let mut stack = vec![p.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                stack.push(e.path());
            } else if let Ok(md) = e.metadata() {
                if !is_placeholder(md.file_attributes()) {
                    total += md.len();
                }
            }
        }
    }
    total
}

fn older_than(md: &std::fs::Metadata, hours: u64) -> bool {
    if hours == 0 {
        return true;
    }
    let cut = SystemTime::now() - Duration::from_secs(hours * 3600);
    md.modified().map(|m| m < cut).unwrap_or(false)
}

/// своё (журнал, куски «Повтора») во временной папке не трогаем
fn ours(name: &str) -> bool {
    name.to_lowercase().starts_with("autoclicker")
}

/// Сколько освободится, если стереть содержимое `dir` (только то, что старше `hours` часов).
/// None — папку не дали прочитать (нужны права администратора).
fn part_size(dir: &Path, hours: u64) -> Option<u64> {
    let rd = std::fs::read_dir(dir).ok()?;
    let mut total = 0u64;
    for e in rd.flatten() {
        let Ok(ft) = e.file_type() else { continue };
        let Ok(md) = e.metadata() else { continue };
        if ft.is_symlink() || ours(&e.file_name().to_string_lossy()) || !older_than(&md, hours) {
            continue;
        }
        total += if ft.is_dir() { tree_size(&e.path()) } else { md.len() };
    }
    Some(total)
}

// ---------------- очистка ----------------

pub const CAT_NAMES: [&str; 10] = [
    "Временные файлы",
    "Кэш браузеров",
    "Кэш и логи Roblox",
    "Кэш программ (Discord, Steam…)",
    "Кэш шейдеров видеокарты",
    "Отчёты об ошибках, дампы",
    "Скачанные обновления Windows",
    "Оптимизация доставки",
    "Корзина",
    "Гибернация (hiberfil.sys)",
];
/// что отмечено сразу (корзину и гибернацию — только если сам захочешь)
pub const CAT_DEFAULT: [bool; 10] = [true, true, true, true, true, true, true, true, false, false];
/// для этих пунктов Windows спросит разрешение (права администратора)
pub const CAT_ADMIN: [bool; 10] = [false, false, false, false, false, false, true, true, false, true];
pub const CAT_RECYCLE: usize = 8;
pub const CAT_HIBER: usize = 9;

fn env_p(k: &str) -> PathBuf {
    std::env::var_os(k).map(PathBuf::from).unwrap_or_default()
}
fn windir() -> PathBuf {
    let w = env_p("SystemRoot");
    if w.as_os_str().is_empty() { PathBuf::from(format!("{}:\\Windows", system_letter())) } else { w }
}

fn chromium_parts(base: &Path, out: &mut Vec<PathBuf>) {
    for s in ["ShaderCache", "GrShaderCache", "GraphiteDawnCache"] {
        out.push(base.join(s));
    }
    if let Ok(rd) = std::fs::read_dir(base) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if n == "Default" || n.starts_with("Profile ") || n == "Guest Profile" {
                for s in ["Cache", "Code Cache", "GPUCache", "Service Worker\\CacheStorage", "DawnCache", "DawnGraphiteCache", "DawnWebGPUCache"] {
                    out.push(e.path().join(s));
                }
            }
        }
    }
}

/// Папки, содержимое которых можно стереть без прав администратора, и «не трогать моложе N часов».
fn user_parts(cat: usize) -> Vec<(PathBuf, u64)> {
    let la = env_p("LOCALAPPDATA");
    let ra = env_p("APPDATA");
    let tmp = std::env::temp_dir();
    let mut v: Vec<PathBuf> = Vec::new();
    let mut hours = 0;
    match cat {
        0 => {
            // файлы, которые программы прямо сейчас используют, — свежие; их не трогаем
            if tmp.to_string_lossy().to_lowercase().contains("\\temp") {
                v.push(tmp.clone());
            }
            hours = 24;
        }
        1 => {
            for b in [
                "Google\\Chrome\\User Data",
                "Microsoft\\Edge\\User Data",
                "Yandex\\YandexBrowser\\User Data",
                "BraveSoftware\\Brave-Browser\\User Data",
                "Vivaldi\\User Data",
                "Chromium\\User Data",
            ] {
                chromium_parts(&la.join(b), &mut v);
            }
            for b in ["Opera Software\\Opera Stable", "Opera Software\\Opera GX Stable"] {
                for s in ["Cache", "Default\\Cache"] {
                    v.push(la.join(b).join(s));
                }
                for s in ["Cache", "Code Cache", "GPUCache", "Default\\Code Cache", "Default\\GPUCache"] {
                    v.push(ra.join(b).join(s));
                }
            }
            if let Ok(rd) = std::fs::read_dir(la.join("Mozilla\\Firefox\\Profiles")) {
                for e in rd.flatten() {
                    v.push(e.path().join("cache2"));
                    v.push(e.path().join("startupCache"));
                }
            }
        }
        2 => {
            for s in ["Roblox\\logs", "Roblox\\Downloads", "Roblox\\rbx-storage"] {
                v.push(la.join(s));
            }
            v.push(tmp.join("Roblox"));
        }
        3 => {
            for s in [
                "discord\\Cache",
                "discord\\Code Cache",
                "discord\\GPUCache",
                "Microsoft\\Teams\\Cache",
                "Microsoft\\Teams\\Service Worker\\CacheStorage",
                "Code\\Cache",
                "Code\\CachedData",
                "Code\\GPUCache",
            ] {
                v.push(ra.join(s));
            }
            for s in ["Spotify\\Data", "Steam\\htmlcache", "EpicGamesLauncher\\Saved\\webcache", "EpicGamesLauncher\\Saved\\webcache_4147", "EpicGamesLauncher\\Saved\\webcache_4430"] {
                v.push(la.join(s));
            }
        }
        4 => {
            for s in ["D3DSCache", "NVIDIA\\DXCache", "NVIDIA\\GLCache", "AMD\\DxCache", "AMD\\DxcCache", "AMD\\GLCache", "AMD\\VkCache", "Intel\\ShaderCache"] {
                v.push(la.join(s));
            }
        }
        5 => {
            for s in ["CrashDumps", "Microsoft\\Windows\\WER\\ReportArchive", "Microsoft\\Windows\\WER\\ReportQueue"] {
                v.push(la.join(s));
            }
        }
        _ => {}
    }
    v.into_iter().filter(|p| safe_dir(p) && p.is_dir()).map(|p| (p, hours)).collect()
}

/// Папки, которые стираются только с правами администратора (часть «Временных файлов» и «Отчётов»).
fn admin_parts(cat: usize) -> Vec<(PathBuf, u64)> {
    let w = windir();
    let pd = env_p("ProgramData");
    match cat {
        0 => vec![(w.join("Temp"), 24)],
        5 => vec![
            (pd.join("Microsoft\\Windows\\WER\\ReportArchive"), 0),
            (pd.join("Microsoft\\Windows\\WER\\ReportQueue"), 0),
            (w.join("Minidump"), 0),
        ],
        6 => vec![(w.join("SoftwareDistribution\\Download"), 0)],
        7 => vec![(w.join("ServiceProfiles\\NetworkService\\AppData\\Local\\Microsoft\\Windows\\DeliveryOptimization\\Cache"), 0)],
        _ => vec![],
    }
}

fn recycle_size() -> u64 {
    use windows_sys::Win32::UI::Shell::{SHQueryRecycleBinW, SHQUERYRBINFO};
    let mut q: SHQUERYRBINFO = unsafe { std::mem::zeroed() };
    q.cbSize = std::mem::size_of::<SHQUERYRBINFO>() as u32;
    let hr = unsafe { SHQueryRecycleBinW(std::ptr::null(), &mut q) };
    let s = q.i64Size;
    if hr < 0 { 0 } else { s.max(0) as u64 }
}

/// hiberfil.sys в корне системного диска (размер — из списка файлов: сам файл занят Windows)
fn hiber_size() -> u64 {
    let root = PathBuf::from(format!("{}:\\", system_letter()));
    std::fs::read_dir(root)
        .ok()
        .and_then(|rd| {
            rd.flatten().find(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case("hiberfil.sys")).and_then(|e| e.metadata().ok())
        })
        .map(|m| m.len())
        .unwrap_or(0)
}

/// Удалить папку со всем содержимым; занятые файлы пропускаем и идём дальше.
fn rm_tree(p: &Path) {
    if let Ok(rd) = std::fs::read_dir(p) {
        for e in rd.flatten() {
            let ep = e.path();
            match e.file_type() {
                // ссылка на другую папку — убираем саму ссылку, не трогая то, куда она ведёт
                Ok(ft) if ft.is_symlink() => {
                    let _ = std::fs::remove_dir(&ep).or_else(|_| std::fs::remove_file(&ep));
                }
                Ok(ft) if ft.is_dir() => rm_tree(&ep),
                _ => rm_file(&ep),
            }
        }
    }
    let _ = std::fs::remove_dir(p);
}

fn rm_file(p: &Path) {
    if std::fs::remove_file(p).is_err() {
        // «только чтение» — снимаем и пробуем ещё раз
        if let Ok(md) = std::fs::metadata(p) {
            let mut perm = md.permissions();
            if perm.readonly() {
                #[allow(clippy::permissions_set_readonly_false)]
                perm.set_readonly(false);
                let _ = std::fs::set_permissions(p, perm);
                let _ = std::fs::remove_file(p);
            }
        }
    }
}

/// Папку можно чистить: полный путь, не корень диска и не сама папка профиля/Windows
/// (защита от странных переменных окружения вроде TEMP=C:\).
fn safe_dir(p: &Path) -> bool {
    if !p.is_absolute() || p.components().count() < 3 {
        return false;
    }
    let lp = p.to_string_lossy().trim_end_matches('\\').to_lowercase();
    for k in ["USERPROFILE", "LOCALAPPDATA", "APPDATA", "SystemRoot", "ProgramData", "ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(v) = std::env::var_os(k) {
            if v.to_string_lossy().trim_end_matches('\\').to_lowercase() == lp {
                return false;
            }
        }
    }
    true
}

/// Стереть содержимое папки (саму папку оставить), только то, что старше `hours` часов.
fn wipe(dir: &Path, hours: u64) {
    if !safe_dir(dir) {
        crate::trace(&format!("disk: не чищу {} — подозрительный путь", dir.display()));
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let Ok(ft) = e.file_type() else { continue };
        let Ok(md) = e.metadata() else { continue };
        if ours(&e.file_name().to_string_lossy()) || !older_than(&md, hours) {
            continue;
        }
        let ep = e.path();
        if ft.is_symlink() {
            let _ = std::fs::remove_dir(&ep).or_else(|_| std::fs::remove_file(&ep));
        } else if ft.is_dir() {
            rm_tree(&ep);
        } else {
            rm_file(&ep);
        }
    }
}

fn b64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        s.push(T[(n >> 18) as usize & 63] as char);
        s.push(T[(n >> 12) as usize & 63] as char);
        s.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        s.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    s
}

fn ps_q(p: &Path) -> String {
    format!("'{}'", p.to_string_lossy().replace('\'', "''"))
}

/// Запустить PowerShell с правами администратора (Windows покажет окно «Разрешить?») и дождаться.
/// Err — пользователь не разрешил.
pub fn run_elevated(script: &str, owner: isize) -> Result<u32, String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
    use windows_sys::Win32::UI::Shell::{ShellExecuteExW, SHELLEXECUTEINFOW};
    let bytes: Vec<u8> = script.encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
    let params = wide(&format!(
        "-NoProfile -NonInteractive -ExecutionPolicy Bypass -WindowStyle Hidden -EncodedCommand {}",
        b64(&bytes)
    ));
    let verb = wide("runas");
    let file = wide("powershell.exe");
    let mut si: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    si.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
    si.fMask = 0x40; // SEE_MASK_NOCLOSEPROCESS
    si.hwnd = owner as _;
    si.lpVerb = verb.as_ptr();
    si.lpFile = file.as_ptr();
    si.lpParameters = params.as_ptr();
    si.nShow = 0;
    if unsafe { ShellExecuteExW(&mut si) } == 0 {
        return Err("Windows не получила разрешения (нажали «Нет»)".into());
    }
    let h = si.hProcess;
    if h.is_null() {
        return Ok(0);
    }
    let mut code = 0u32;
    unsafe {
        WaitForSingleObject(h, 15 * 60 * 1000);
        GetExitCodeProcess(h, &mut code);
        CloseHandle(h);
    }
    Ok(code)
}

pub fn is_admin() -> bool {
    unsafe { windows_sys::Win32::UI::Shell::IsUserAnAdmin() != 0 }
}

// ---------------- фоновый замер ----------------

#[derive(Clone)]
pub struct Big {
    pub name: String,
    pub path: PathBuf,
    pub size: u64,
    /// папка пользователя (её можно перенести на другой диск)
    pub kf: Option<usize>,
}

struct ScanState {
    /// сколько освободит каждый пункт (None — ещё не посчитано или не дали прочитать)
    cats: [Option<u64>; 10],
    /// часть пункта, которую можно стереть только с правами администратора
    admin: [u64; 10],
    big: Vec<Big>,
    now: String,
    at: Option<Instant>,
}

static SCAN: Mutex<ScanState> =
    Mutex::new(ScanState { cats: [None; 10], admin: [0; 10], big: Vec::new(), now: String::new(), at: None });
static SCAN_BUSY: AtomicBool = AtomicBool::new(false);
/// растёт при каждом новом результате — окно знает, когда перерисоваться
pub static GEN: AtomicU64 = AtomicU64::new(0);

pub fn scan_busy() -> bool {
    SCAN_BUSY.load(Relaxed)
}
/// что сейчас считается («Загрузки»…)
pub fn scan_now() -> String {
    SCAN.lock().map(|s| s.now.clone()).unwrap_or_default()
}
pub fn cat_sizes() -> [Option<u64>; 10] {
    SCAN.lock().map(|s| s.cats).unwrap_or([None; 10])
}
/// самые большие папки, по убыванию
pub fn big() -> Vec<Big> {
    let mut v = SCAN.lock().map(|s| s.big.clone()).unwrap_or_default();
    v.sort_by(|a, b| b.size.cmp(&a.size));
    v
}
/// мерили недавно — заново не надо
pub fn scanned_recently(secs: u64) -> bool {
    SCAN.lock().ok().and_then(|s| s.at).is_some_and(|t| t.elapsed() < Duration::from_secs(secs))
}

fn big_targets() -> Vec<(String, PathBuf, Option<usize>)> {
    let sys = system_letter();
    let mut v: Vec<(String, PathBuf, Option<usize>)> = Vec::new();
    for i in 0..KF_NAMES.len() {
        if let Some(p) = known_path(i) {
            if drive_of(&p) == Some(sys) && p.is_dir() {
                // папки в OneDrive переносит сам OneDrive
                let movable = !p.to_string_lossy().to_lowercase().contains("onedrive");
                v.push((KF_NAMES[i].to_string(), p, movable.then_some(i)));
            }
        }
    }
    let la = env_p("LOCALAPPDATA");
    if la.is_dir() {
        v.push(("Данные программ (AppData\\Local)".into(), la, None));
    }
    let ra = env_p("APPDATA");
    if ra.is_dir() {
        v.push(("Данные программ (AppData\\Roaming)".into(), ra, None));
    }
    let root = PathBuf::from(format!("{sys}:\\"));
    for (dir, name) in [("Program Files", "Программы (Program Files)"), ("Program Files (x86)", "Программы (Program Files x86)"), ("ProgramData", "Общие данные программ (ProgramData)")] {
        let p = root.join(dir);
        if p.is_dir() {
            v.push((name.into(), p, None));
        }
    }
    const SKIP: [&str; 18] = [
        "windows",
        "users",
        "program files",
        "program files (x86)",
        "programdata",
        "$recycle.bin",
        "system volume information",
        "recovery",
        "$winreagent",
        "config.msi",
        "documents and settings",
        "perflogs",
        "$sysreset",
        "$windows.~bt",
        "$windows.~ws",
        "onedrivetemp",
        "msocache",
        "boot",
    ];
    if let Ok(rd) = std::fs::read_dir(&root) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            let is_dir = e.file_type().map(|t| t.is_dir() && !t.is_symlink()).unwrap_or(false);
            if !is_dir || SKIP.contains(&n.to_lowercase().as_str()) {
                continue;
            }
            let name = if n.eq_ignore_ascii_case("Windows.old") { "Старая Windows (Windows.old)".to_string() } else { format!("{sys}:\\{n}") };
            v.push((name, e.path(), None));
        }
    }
    v
}

/// Посчитать всё заново (в фоне): мусор по пунктам и самые большие папки системного диска.
pub fn start_scan() {
    if SCAN_BUSY.swap(true, Relaxed) {
        return;
    }
    if let Ok(mut s) = SCAN.lock() {
        s.cats = [None; 10];
        s.admin = [0; 10];
        s.big.clear();
    }
    std::thread::spawn(|| {
        refresh_drives();
        for c in 0..CAT_NAMES.len() {
            if let Ok(mut s) = SCAN.lock() {
                s.now = CAT_NAMES[c].to_string();
            }
            let (size, admin) = match c {
                CAT_RECYCLE => (Some(recycle_size()), 0),
                CAT_HIBER => {
                    let h = hiber_size();
                    (Some(h), h)
                }
                _ => {
                    let mut user = 0u64;
                    for (p, h) in user_parts(c) {
                        user += part_size(&p, h).unwrap_or(0);
                    }
                    let mut adm = 0u64;
                    let mut known = true;
                    for (p, h) in admin_parts(c) {
                        match part_size(&p, h) {
                            Some(b) => adm += b,
                            None => known = !p.exists() && known,
                        }
                    }
                    let total = user + adm;
                    // только админские папки, и их не дали прочитать — размер неизвестен
                    if !known && total == 0 && CAT_ADMIN[c] { (None, 0) } else { (Some(total), adm) }
                }
            };
            if let Ok(mut s) = SCAN.lock() {
                s.cats[c] = size;
                s.admin[c] = admin;
            }
            GEN.fetch_add(1, Relaxed);
        }
        crate::trace("disk: мусор посчитан");
        for (name, p, kf) in big_targets() {
            if let Ok(mut s) = SCAN.lock() {
                s.now = name.clone();
            }
            let size = tree_size(&p);
            if let Ok(mut s) = SCAN.lock() {
                s.big.push(Big { name, path: p, size, kf });
            }
            GEN.fetch_add(1, Relaxed);
        }
        if let Ok(mut s) = SCAN.lock() {
            s.now.clear();
            s.at = Some(Instant::now());
        }
        SCAN_BUSY.store(false, Relaxed);
        GEN.fetch_add(1, Relaxed);
        crate::trace("disk: замер готов");
    });
}

// ---------------- очистка (в фоне) ----------------

static CLEAN_BUSY: AtomicBool = AtomicBool::new(false);
static CLEAN_DONE: Mutex<Option<String>> = Mutex::new(None);

pub fn clean_busy() -> bool {
    CLEAN_BUSY.load(Relaxed)
}
/// итог очистки (один раз)
pub fn take_clean() -> Option<String> {
    CLEAN_DONE.lock().ok().and_then(|mut g| g.take())
}

/// Почистить отмеченные пункты. Для пунктов с правами администратора Windows спросит разрешение один раз.
/// Понадобятся ли для очистки права администратора (Windows спросит «Разрешить?»).
pub fn clean_needs_admin(sel: &[bool; 10]) -> bool {
    if is_admin() {
        return false;
    }
    let admin_sz = SCAN.lock().map(|s| s.admin).unwrap_or([0; 10]);
    let need = (0..10).any(|c| sel[c] && CAT_ADMIN[c]);
    need || [0usize, 5].iter().any(|&c| sel[c] && admin_sz[c] > 100 * MB)
}

/// `elevate` — можно ли просить права администратора (пользователь согласился в нашем окне).
pub fn start_clean(sel: [bool; 10], owner: isize, elevate: bool) {
    if CLEAN_BUSY.swap(true, Relaxed) {
        return;
    }
    let admin_sz = SCAN.lock().map(|s| s.admin).unwrap_or([0; 10]);
    std::thread::spawn(move || {
        let sys = PathBuf::from(format!("{}:\\", system_letter()));
        let before = free_space(&sys).map(|f| f.0).unwrap_or(0);
        for c in 0..6 {
            if sel[c] {
                for (p, h) in user_parts(c) {
                    wipe(&p, h);
                }
            }
        }
        if sel[CAT_RECYCLE] {
            use windows_sys::Win32::UI::Shell::SHEmptyRecycleBinW;
            // без вопроса, без окна хода и без звука
            unsafe { SHEmptyRecycleBinW(owner as _, std::ptr::null(), 1 | 2 | 4) };
        }
        // с правами администратора: обязательные пункты + большие куски «Временных» и «Отчётов»
        let need = (0..10).any(|c| sel[c] && CAT_ADMIN[c]);
        let mut ps = String::from("$ErrorActionPreference='SilentlyContinue'\n$old=(Get-Date).AddDays(-1)\n\
            function Wipe($d,$h){ if(Test-Path -LiteralPath $d){ Get-ChildItem -LiteralPath $d -Force | \
            Where-Object { $h -eq 0 -or $_.LastWriteTime -lt $old } | Remove-Item -Recurse -Force } }\n");
        let mut any = false;
        for c in [0usize, 5] {
            if sel[c] && (need || admin_sz[c] > 100 * MB) {
                for (p, h) in admin_parts(c) {
                    ps += &format!("Wipe {} {}\n", ps_q(&p), h);
                    any = true;
                }
                if c == 5 {
                    ps += &format!("Remove-Item -LiteralPath {} -Force\n", ps_q(&windir().join("MEMORY.DMP")));
                }
            }
        }
        if sel[6] {
            ps += "Stop-Service wuauserv,bits -Force\n";
            for (p, _) in admin_parts(6) {
                ps += &format!("Wipe {} 0\n", ps_q(&p));
            }
            ps += "Start-Service wuauserv,bits\n";
            any = true;
        }
        if sel[7] {
            ps += "Delete-DeliveryOptimizationCache -Force\n";
            for (p, _) in admin_parts(7) {
                ps += &format!("Wipe {} 0\n", ps_q(&p));
            }
            any = true;
        }
        if sel[CAT_HIBER] {
            ps += "powercfg /hibernate off\n";
            any = true;
        }
        let mut denied = false;
        if any && !elevate {
            crate::trace("disk: права администратора не разрешены — только своё");
            denied = true;
        } else if any {
            crate::trace("disk: очистка с правами администратора");
            if let Err(e) = run_elevated(&ps, owner) {
                crate::trace(&format!("disk: {e}"));
                denied = true;
            }
        }
        std::thread::sleep(Duration::from_millis(500));
        let after = free_space(&sys).map(|f| f.0).unwrap_or(0);
        let freed = after.saturating_sub(before);
        let l = system_letter();
        let mut msg = if freed >= MB {
            format!("✓ Освободил {} — теперь на диске {l}: свободно {}.", size_text(freed), size_text(after))
        } else {
            format!("✓ Почистил. Почти всё уже было чисто — на диске {l}: свободно {}.", size_text(after))
        };
        if denied {
            msg += " Обновления/гибернацию не тронул: Windows не получила разрешения.";
        }
        crate::trace(&format!("disk: очистка: {msg}"));
        if let Ok(mut g) = CLEAN_DONE.lock() {
            *g = Some(msg);
        }
        CLEAN_BUSY.store(false, Relaxed);
        start_scan();
    });
}

// ---------------- перенос на другой диск (в фоне) ----------------

pub struct Moved {
    pub what: String,
    pub dst: PathBuf,
    pub moved: u64,
    pub skipped: usize,
    pub kf: Option<usize>,
    /// это папка записей программы
    pub rec: bool,
}

static MV_BUSY: AtomicBool = AtomicBool::new(false);
static MV_DONE: AtomicU64 = AtomicU64::new(0);
static MV_TOTAL: AtomicU64 = AtomicU64::new(0);
static MV_WHAT: Mutex<String> = Mutex::new(String::new());
static MV_RES: Mutex<Option<Result<Moved, String>>> = Mutex::new(None);

pub fn move_busy() -> bool {
    MV_BUSY.load(Relaxed)
}
/// что переносится и сколько процентов готово
pub fn move_progress() -> (String, u32) {
    let t = MV_TOTAL.load(Relaxed).max(1);
    let d = MV_DONE.load(Relaxed).min(t);
    (MV_WHAT.lock().map(|s| s.clone()).unwrap_or_default(), (d * 100 / t) as u32)
}
pub fn take_move() -> Option<Result<Moved, String>> {
    MV_RES.lock().ok().and_then(|mut g| g.take())
}

fn unique(p: PathBuf) -> PathBuf {
    if !p.exists() {
        return p;
    }
    let dir = p.parent().map(Path::to_path_buf).unwrap_or_default();
    let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (2..).map(|n| dir.join(format!("{stem} ({n}){ext}"))).find(|q| !q.exists()).unwrap_or(p)
}

/// Перенести файл: на том же диске — мгновенно, на другой — копия кусками (виден ход), время и
/// атрибуты как были, потом оригинал удаляется. Занятый файл остаётся на месте.
fn move_file(s: &Path, d: PathBuf) -> bool {
    use windows_sys::Win32::Storage::FileSystem::{GetFileAttributesW, SetFileAttributesW};
    let d = unique(d);
    let len = std::fs::metadata(s).map(|m| m.len()).unwrap_or(0);
    if std::fs::rename(s, &d).is_ok() {
        MV_DONE.fetch_add(len, Relaxed);
        return true;
    }
    let copied = (|| -> std::io::Result<()> {
        let mut fi = std::fs::File::open(s)?;
        let mut fo = std::fs::File::create(&d)?;
        let mut buf = vec![0u8; 4 << 20];
        loop {
            let n = fi.read(&mut buf)?;
            if n == 0 {
                break;
            }
            fo.write_all(&buf[..n])?;
            MV_DONE.fetch_add(n as u64, Relaxed);
        }
        fo.flush()?;
        let md = fi.metadata()?;
        let mut t = std::fs::FileTimes::new();
        if let Ok(m) = md.modified() {
            t = t.set_modified(m);
        }
        if let Ok(a) = md.accessed() {
            t = t.set_accessed(a);
        }
        {
            use std::os::windows::fs::FileTimesExt;
            if let Ok(c) = md.created() {
                t = t.set_created(c);
            }
        }
        fo.set_times(t)?;
        Ok(())
    })();
    if copied.is_err() {
        let _ = std::fs::remove_file(&d);
        return false;
    }
    unsafe {
        let ws = wide_p(s);
        let a = GetFileAttributesW(ws.as_ptr());
        if a != u32::MAX {
            SetFileAttributesW(wide_p(&d).as_ptr(), a);
            // «только чтение» мешает удалить оригинал
            SetFileAttributesW(ws.as_ptr(), a & !1);
        }
    }
    if std::fs::remove_file(s).is_err() {
        // оригинал занят — копию убираем, чтобы файл не лежал дважды
        unsafe {
            SetFileAttributesW(wide_p(&d).as_ptr(), 0x80);
        }
        let _ = std::fs::remove_file(&d);
        return false;
    }
    true
}

fn move_tree(s: &Path, d: &Path, skipped: &mut usize) {
    let Ok(rd) = std::fs::read_dir(s) else { return };
    for e in rd.flatten() {
        let Ok(ft) = e.file_type() else { continue };
        let target = d.join(e.file_name());
        if ft.is_symlink() {
            *skipped += 1;
        } else if ft.is_dir() {
            if std::fs::create_dir_all(&target).is_ok() {
                move_tree(&e.path(), &target, skipped);
                let _ = std::fs::remove_dir(e.path());
            } else {
                *skipped += 1;
            }
        } else if !move_file(&e.path(), target) {
            *skipped += 1;
        }
    }
}

/// Перенести папку `src` в `dst` (в фоне). `kf` — папка пользователя: после переноса Windows
/// запомнит новое место (Проводник, «Сохранить как…» и браузеры будут класть файлы туда).
pub fn start_move(what: String, src: PathBuf, dst: PathBuf, kf: Option<usize>, rec: bool) {
    if MV_BUSY.swap(true, Relaxed) {
        return;
    }
    MV_DONE.store(0, Relaxed);
    MV_TOTAL.store(1, Relaxed);
    if let Ok(mut w) = MV_WHAT.lock() {
        *w = what.clone();
    }
    std::thread::spawn(move || {
        let res = (|| -> Result<Moved, String> {
            let total = tree_size(&src);
            MV_TOTAL.store(total.max(1), Relaxed);
            let l = drive_of(&dst).unwrap_or('?');
            if let Some((free, _)) = free_space(&dst) {
                if drive_of(&src) != drive_of(&dst) && free < total + 300 * MB {
                    return Err(format!("на диске {l}: не хватит места: нужно {}, свободно {}", size_text(total), size_text(free)));
                }
            }
            std::fs::create_dir_all(&dst).map_err(|e| format!("не получилось создать папку {}: {e}", dst.display()))?;
            let mut skipped = 0usize;
            move_tree(&src, &dst, &mut skipped);
            if let Some(i) = kf {
                if !set_known_path(i, &dst) {
                    return Err(format!("файлы уже в {}, но Windows не дала сменить место папки «{}»", dst.display(), KF_NAMES[i]));
                }
            }
            if rec {
                let _ = std::fs::remove_dir(&src);
            }
            Ok(Moved { what: what.clone(), dst: dst.clone(), moved: MV_DONE.load(Relaxed), skipped, kf, rec })
        })();
        crate::trace(&format!("disk: перенос {:?}", res.as_ref().map(|m| (m.dst.display().to_string(), m.moved, m.skipped))));
        if let Ok(mut g) = MV_RES.lock() {
            *g = Some(res);
        }
        MV_BUSY.store(false, Relaxed);
        start_scan();
    });
}

/// Куда переносить папку пользователя на диск `l`: «D:\Имя\Загрузки» (как предлагает Windows).
pub fn move_target(l: char, src: &Path) -> PathBuf {
    let user = std::env::var("USERNAME").unwrap_or_else(|_| "User".into());
    let leaf = src.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Папка".into());
    PathBuf::from(format!("{l}:\\{user}")).join(leaf)
}

/// Строка для ИИ-помощника: сколько свободно на дисках.
pub fn summary() -> String {
    drives()
        .iter()
        .map(|d| format!("{}: свободно {} из {}", d.letter, size_text(d.free), size_text(d.total)))
        .collect::<Vec<_>>()
        .join("; ")
}
