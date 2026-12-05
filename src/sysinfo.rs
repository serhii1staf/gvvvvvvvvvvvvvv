//! «Умный подбор»: что за компьютер (процессор, память, видеокарта, ноутбук, частота экрана),
//! насколько он загружен прямо сейчас и какие настройки дадут больше FPS.
//! Всё читается обычными средствами Windows (реестр, счётчики процессора/памяти) — без драйверов и без интернета.

use std::ptr::null_mut;
use std::time::Instant;

use windows_sys::Win32::Foundation::{CloseHandle, FILETIME};
use windows_sys::Win32::Graphics::Gdi::{EnumDisplaySettingsW, DEVMODEW, ENUM_CURRENT_SETTINGS};
use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_ANY};
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::Threading::{GetProcessTimes, GetSystemTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

use crate::gfx::wide;

pub const TIER_NAMES: [&str; 3] = ["Слабый ПК", "Средний ПК", "Мощный ПК"];

#[derive(Clone, Default)]
pub struct Spec {
    pub cpu: String,
    pub threads: u32,
    pub ram_gb: f32,
    /// (название, видеопамять в ГБ)
    pub gpus: Vec<(String, f32)>,
    /// 0 — встроенная, 1 — отдельная попроще, 2 — отдельная мощная
    pub gpu_class: u8,
    pub laptop: bool,
    pub on_battery: bool,
    pub hz: u32,
    /// 0 слабый · 1 средний · 2 мощный
    pub tier: u8,
    pub score: u32,
}

/// Прочитать значение HKLM (строку или число) как байты.
fn reg_raw(key: &str, name: &str) -> Option<Vec<u8>> {
    let k = wide(key);
    let n = wide(name);
    let mut buf = vec![0u8; 1024];
    let mut len = buf.len() as u32;
    let mut ty = 0u32;
    unsafe {
        let r = RegGetValueW(HKEY_LOCAL_MACHINE, k.as_ptr(), n.as_ptr(), RRF_RT_ANY, &mut ty, buf.as_mut_ptr() as _, &mut len);
        if r != 0 {
            return None;
        }
    }
    buf.truncate(len as usize);
    Some(buf)
}

fn reg_str(key: &str, name: &str) -> Option<String> {
    let b = reg_raw(key, name)?;
    let w: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&c| c != 0).collect();
    let s = String::from_utf16_lossy(&w).trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

fn reg_num(key: &str, name: &str) -> Option<u64> {
    let b = reg_raw(key, name)?;
    match b.len() {
        8.. => Some(u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]])),
        4..=7 => Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as u64),
        _ => None,
    }
}

const GPU_CLASS: &str = "SYSTEM\\CurrentControlSet\\Control\\Class\\{4d36e968-e325-11ce-bfc1-08002be10318}";

fn gpus() -> Vec<(String, f32)> {
    let mut out: Vec<(String, f32)> = Vec::new();
    for i in 0..10 {
        let key = format!("{GPU_CLASS}\\{i:04}");
        let Some(name) = reg_str(&key, "DriverDesc") else { continue };
        let low = name.to_lowercase();
        if ["basic display", "basic render", "remote", "virtual", "parsec", "meta ", "idd", "dummy"]
            .iter()
            .any(|x| low.contains(x))
        {
            continue;
        }
        let vram = reg_num(&key, "HardwareInformation.qwMemorySize")
            .or_else(|| reg_num(&key, "HardwareInformation.MemorySize"))
            .unwrap_or(0);
        if !out.iter().any(|(n, _)| *n == name) {
            out.push((name, vram as f32 / (1u64 << 30) as f32));
        }
    }
    out
}

/// Класс видеокарты по названию: 0 — встроенная, 1 — отдельная попроще, 2 — мощная.
fn gpu_class_of(name: &str, vram: f32) -> u8 {
    let n = name.to_lowercase();
    let discrete_nv = n.contains("nvidia") || n.contains("geforce") || n.contains("quadro");
    let discrete_amd = n.contains("radeon rx") || n.contains("radeon pro") || n.contains("rx ");
    let intel_arc = n.contains("arc a") || n.contains("arc b");
    if n.contains(" mx") || n.contains("gt 7") || n.contains("gt 10") {
        return 1;
    }
    if n.contains("rtx") || intel_arc {
        return 2;
    }
    if discrete_amd {
        for s in ["rx 6", "rx 7", "rx 9"] {
            if n.contains(s) {
                return 2;
            }
        }
        return 1;
    }
    if discrete_nv {
        // GTX 1070/1080/1660 Super/Ti и т.п. — тянут Roblox отлично
        if vram >= 6.0 {
            return 2;
        }
        return 1;
    }
    0
}

pub fn detect() -> Spec {
    let mut s = Spec::default();
    s.cpu = reg_str("HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0", "ProcessorNameString")
        .map(|c| c.split_whitespace().collect::<Vec<_>>().join(" "))
        .unwrap_or_else(|| "Процессор".into());
    s.threads = std::thread::available_parallelism().map(|n| n.get() as u32).unwrap_or(4);
    unsafe {
        let mut m: MEMORYSTATUSEX = std::mem::zeroed();
        m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut m) != 0 {
            s.ram_gb = m.ullTotalPhys as f32 / (1u64 << 30) as f32;
        }
        let mut p: SYSTEM_POWER_STATUS = std::mem::zeroed();
        if GetSystemPowerStatus(&mut p) != 0 {
            s.laptop = p.BatteryFlag != 128 && p.BatteryFlag != 255;
            s.on_battery = s.laptop && p.ACLineStatus == 0;
        }
        let mut dm: DEVMODEW = std::mem::zeroed();
        dm.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
        if EnumDisplaySettingsW(std::ptr::null(), ENUM_CURRENT_SETTINGS, &mut dm) != 0 {
            s.hz = dm.dmDisplayFrequency;
        }
    }
    s.gpus = gpus();
    s.gpu_class = s.gpus.iter().map(|(n, v)| gpu_class_of(n, *v)).max().unwrap_or(0);

    // баллы: память 0–2, потоки 0–2, видеокарта 0/2/4
    let ram = if s.ram_gb >= 15.0 { 2 } else if s.ram_gb >= 7.5 { 1 } else { 0 };
    let cpu = if s.threads >= 12 { 2 } else if s.threads >= 6 { 1 } else { 0 };
    let gpu = [0u32, 2, 4][s.gpu_class as usize];
    s.score = ram + cpu + gpu;
    s.tier = if s.score >= 6 && s.gpu_class == 2 {
        2
    } else if s.score >= 3 {
        1
    } else {
        0
    };
    s
}

// ---------------- нагрузка в реальном времени ----------------

#[derive(Clone, Copy, Default)]
pub struct Load {
    /// загрузка процессора, %
    pub cpu: f32,
    /// занято памяти, %
    pub ram: f32,
    /// свободно памяти, ГБ
    pub ram_free_gb: f32,
    /// игра: процессор (% от всего процессора) и память (МБ)
    pub game_cpu: f32,
    pub game_mb: f32,
    pub valid: bool,
}

fn ft(f: &FILETIME) -> u64 {
    (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64
}

#[derive(Default)]
pub struct Meter {
    sys: Option<(u64, u64, u64)>,
    proc_: Option<(u32, u64, Instant)>,
    pub last: Load,
    /// сглаженные значения (чтобы цифры не прыгали)
    pub smooth: Load,
}

impl Meter {
    pub fn sample(&mut self, pid: u32, threads: u32) -> Load {
        let mut l = Load::default();
        unsafe {
            let (mut i, mut k, mut u): (FILETIME, FILETIME, FILETIME) = std::mem::zeroed();
            if GetSystemTimes(&mut i, &mut k, &mut u) != 0 {
                let cur = (ft(&i), ft(&k), ft(&u));
                if let Some(prev) = self.sys {
                    let idle = cur.0.saturating_sub(prev.0) as f32;
                    let total = (cur.1.saturating_sub(prev.1) + cur.2.saturating_sub(prev.2)) as f32; // kernel включает idle
                    if total > 0.0 {
                        l.cpu = ((total - idle) / total * 100.0).clamp(0.0, 100.0);
                        l.valid = true;
                    }
                }
                self.sys = Some(cur);
            }
            let mut m: MEMORYSTATUSEX = std::mem::zeroed();
            m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
            if GlobalMemoryStatusEx(&mut m) != 0 {
                l.ram = m.dwMemoryLoad as f32;
                l.ram_free_gb = m.ullAvailPhys as f32 / (1u64 << 30) as f32;
            }
            if pid != 0 {
                let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
                if !h.is_null() {
                    let (mut c, mut e, mut kk, mut uu): (FILETIME, FILETIME, FILETIME, FILETIME) = std::mem::zeroed();
                    if GetProcessTimes(h, &mut c, &mut e, &mut kk, &mut uu) != 0 {
                        let busy = ft(&kk) + ft(&uu);
                        let now = Instant::now();
                        if let Some((p, b0, t0)) = self.proc_ {
                            if p == pid {
                                let wall = now.duration_since(t0).as_secs_f32() * 1e7 * threads.max(1) as f32;
                                if wall > 0.0 {
                                    l.game_cpu = (busy.saturating_sub(b0) as f32 / wall * 100.0).clamp(0.0, 100.0);
                                }
                            }
                        }
                        self.proc_ = Some((pid, busy, now));
                    }
                    let mut pm: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
                    pm.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
                    if K32GetProcessMemoryInfo(h, &mut pm, pm.cb) != 0 {
                        l.game_mb = pm.WorkingSetSize as f32 / (1u64 << 20) as f32;
                    }
                    CloseHandle(h);
                }
            } else {
                self.proc_ = None;
            }
        }
        let k = 0.45;
        let s = &mut self.smooth;
        if !s.valid {
            *s = l;
        } else {
            s.cpu += (l.cpu - s.cpu) * k;
            s.ram = l.ram;
            s.ram_free_gb = l.ram_free_gb;
            s.game_cpu += (l.game_cpu - s.game_cpu) * k;
            s.game_mb = l.game_mb;
        }
        s.valid |= l.valid;
        self.last = l;
        l
    }
}

/// Что подобрать для Roblox под этот компьютер.
pub fn pick_rbx(spec: &Spec) -> crate::game::Rbx {
    let mut r = crate::game::Rbx::default();
    match spec.tier {
        0 => r = crate::game::Rbx::potato(),
        1 => {
            r.quality = 1; // Мин
            r.msaa = 1; // без сглаживания
            r.no_grass = true;
            r.low_detail = true;
            r.no_dpi = true;
            if spec.ram_gb < 7.5 {
                r.textures = 1;
            }
        }
        _ => {
            // мощный: картинка как в самом Roblox, только убираем то, что ест FPS зря
            r.msaa = 1;
            r.no_dpi = spec.laptop;
        }
    }
    r
}

/// Советы, которые программа сама сделать не может (или не должна).
pub fn tips(spec: &Spec, load: &Load, roblox: bool) -> Vec<String> {
    let mut v = Vec::new();
    if spec.on_battery {
        v.push("Ноутбук работает от батареи — подключи зарядку: без неё Windows режет частоту процессора и видеокарты.".into());
    }
    if spec.hz >= 75 {
        v.push(format!(
            "Экран {} Гц: в Roblox (Esc → Настройки → «Максимальная частота кадров») поставь {} или больше — иначе FPS упрётся в 60.",
            spec.hz, spec.hz
        ));
    }
    if load.valid && load.ram >= 88.0 {
        v.push(format!(
            "Память почти закончилась (свободно {:.1} ГБ) — закрой лишние вкладки браузера; текстуры Roblox лучше поставить «Низк».",
            load.ram_free_gb
        ));
    }
    if load.valid && load.cpu >= 90.0 && (!roblox || load.game_cpu < load.cpu * 0.6) {
        v.push("Процессор загружен почти полностью, и не игрой — посмотри в Диспетчере задач (Ctrl+Shift+Esc), что его ест.".into());
    }
    if spec.ram_gb > 0.0 && spec.ram_gb < 7.5 {
        v.push("Памяти меньше 8 ГБ — для Roblox и браузера одновременно этого мало, держи открытым только игру.".into());
    }
    v
}
