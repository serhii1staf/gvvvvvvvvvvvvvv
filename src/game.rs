//! Вкладка «Графика»:
//! 1) какая игра запущена (по списку процессов);
//! 2) цветовой фильтр поверх экрана (встроенный в Windows, игру не трогает — для любой игры);
//! 3) настройки графики Roblox — ТОЛЬКО флаги из официального allowlist Roblox
//!    (devforum.roblox.com/t/allowlist-for-local-client-configuration-via-fast-flags/3966569).
//!    Roblox сам разрешает их менять через ClientAppSettings.json — это не чит и не мод клиента.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};

// ---------------- какая игра запущена ----------------

/// (имя exe в нижнем регистре, как показать)
const GAMES: &[(&str, &str)] = &[
    ("robloxplayerbeta.exe", "Roblox"),
    ("windows10universal.exe", "Roblox"),
    ("minecraft.windows.exe", "Minecraft"),
    ("cs2.exe", "Counter-Strike 2"),
    ("fortniteclient-win64-shipping.exe", "Fortnite"),
    ("valorant-win64-shipping.exe", "Valorant"),
    ("r5apex.exe", "Apex Legends"),
    ("r5apex_dx12.exe", "Apex Legends"),
    ("gta5.exe", "GTA V"),
    ("gta5_enhanced.exe", "GTA V"),
    ("rustclient.exe", "Rust"),
    ("dota2.exe", "Dota 2"),
    ("league of legends.exe", "League of Legends"),
    ("overwatch.exe", "Overwatch 2"),
    ("tslgame.exe", "PUBG"),
    ("brawlhalla.exe", "Brawlhalla"),
    ("terraria.exe", "Terraria"),
    ("geometrydash.exe", "Geometry Dash"),
    ("standoff2.exe", "Standoff 2"),
    ("bloodstrike.exe", "Blood Strike"),
    ("marvel-win64-shipping.exe", "Marvel Rivals"),
    ("deltaforceclient-win64-shipping.exe", "Delta Force"),
    ("cod.exe", "Call of Duty"),
    ("blackops6.exe", "Call of Duty"),
    ("warthunder.exe", "War Thunder"),
    ("aces.exe", "War Thunder"),
    ("worldoftanks.exe", "World of Tanks"),
    ("tarkov.exe", "Escape from Tarkov"),
    ("escapefromtarkov.exe", "Escape from Tarkov"),
    ("rainbowsix.exe", "Rainbow Six Siege"),
    ("rainbowsix_vulkan.exe", "Rainbow Six Siege"),
    ("eldenring.exe", "Elden Ring"),
    ("genshinimpact.exe", "Genshin Impact"),
    ("zenlesszonezero.exe", "Zenless Zone Zero"),
    ("starrail.exe", "Honkai: Star Rail"),
    ("osu!.exe", "osu!"),
];

#[derive(Clone, Default, PartialEq)]
pub struct Running {
    /// Красивое имя ("Roblox"), пусто — ничего не нашли.
    pub name: String,
    /// Полный путь к exe Roblox (если запущен) — чтобы точно найти его папку.
    pub roblox_exe: Option<PathBuf>,
    /// Когда запущен Roblox (чтобы понять, видел ли он новые настройки).
    pub roblox_started: Option<SystemTime>,
    /// pid процесса игры (0 — нет)
    pub pid: u32,
}

impl Running {
    pub fn is_roblox(&self) -> bool {
        self.name == "Roblox"
    }
}

fn start_time(pid: u32) -> Option<SystemTime> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let z = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let (mut c, mut e, mut k, mut u) = (z, z, z, z);
        let ok = GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u);
        CloseHandle(h);
        if ok == 0 {
            return None;
        }
        let t = ((c.dwHighDateTime as u64) << 32) | c.dwLowDateTime as u64;
        // FILETIME — сотни наносекунд с 1601 года
        let unix = t.checked_sub(116_444_736_000_000_000)?;
        Some(UNIX_EPOCH + Duration::from_nanos(unix * 100))
    }
}

pub fn exe_path_of(pid: u32) -> Option<PathBuf> {
    exe_path(pid)
}

fn exe_path(pid: u32) -> Option<PathBuf> {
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
        Some(PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])))
    }
}

/// Пробежаться по процессам и найти известную игру. Дёшево (~1 мс), зовём раз в пару секунд.
/// Если запущено несколько — приоритет у той, что сейчас на переднем плане (`fg_exe`).
pub fn detect(fg_exe: &str) -> Running {
    let mut found: Vec<(&'static str, u32, String)> = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap.is_null() || snap == INVALID_HANDLE_VALUE {
            return Running::default();
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut e) != 0;
        while ok {
            let n = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            let exe = String::from_utf16_lossy(&e.szExeFile[..n]).to_lowercase();
            if let Some((_, nice)) = GAMES.iter().find(|(x, _)| *x == exe) {
                found.push((nice, e.th32ProcessID, exe));
            }
            ok = Process32NextW(snap, &mut e) != 0;
        }
        CloseHandle(snap);
    }
    let fg = fg_exe.to_lowercase();
    found.sort_by_key(|(_, _, exe)| if *exe == fg { 0 } else { 1 });
    let Some((nice, pid, _)) = found.first() else {
        return Running::default();
    };
    let (roblox_exe, roblox_started) =
        if *nice == "Roblox" { (exe_path(*pid), start_time(*pid)) } else { (None, None) };
    Running { name: nice.to_string(), roblox_exe, roblox_started, pid: *pid }
}

// ---------------- цветовой фильтр (любая игра) ----------------

pub const COLOR_NAMES: [&str; 8] = ["Обычные", "Сочные", "Ярче", "Контраст", "Тёплые", "Холодные", "Неон", "Ч/Б"];

type M5 = [f32; 25];

const ID: M5 = [
    1.0, 0.0, 0.0, 0.0, 0.0, //
    0.0, 1.0, 0.0, 0.0, 0.0, //
    0.0, 0.0, 1.0, 0.0, 0.0, //
    0.0, 0.0, 0.0, 1.0, 0.0, //
    0.0, 0.0, 0.0, 0.0, 1.0,
];

/// Windows применяет матрицу к строке [r g b a 1]: out = in × M. Сначала a, потом b.
fn mul(a: &M5, b: &M5) -> M5 {
    let mut o = [0.0f32; 25];
    for i in 0..5 {
        for j in 0..5 {
            o[i * 5 + j] = (0..5).map(|k| a[i * 5 + k] * b[k * 5 + j]).sum();
        }
    }
    o
}

fn saturation(s: f32) -> M5 {
    let (lr, lg, lb) = (0.3086 * (1.0 - s), 0.6094 * (1.0 - s), 0.0820 * (1.0 - s));
    [
        lr + s, lr, lr, 0.0, 0.0, //
        lg, lg + s, lg, 0.0, 0.0, //
        lb, lb, lb + s, 0.0, 0.0, //
        0.0, 0.0, 0.0, 1.0, 0.0, //
        0.0, 0.0, 0.0, 0.0, 1.0,
    ]
}

/// Контраст c и яркость b (сдвиг, -1..1).
fn contrast_brightness(c: f32, b: f32) -> M5 {
    let o = 0.5 * (1.0 - c) + b;
    [
        c, 0.0, 0.0, 0.0, 0.0, //
        0.0, c, 0.0, 0.0, 0.0, //
        0.0, 0.0, c, 0.0, 0.0, //
        0.0, 0.0, 0.0, 1.0, 0.0, //
        o, o, o, 0.0, 1.0,
    ]
}

fn tint(r: f32, g: f32, b: f32) -> M5 {
    let mut m = ID;
    m[0] = r;
    m[6] = g;
    m[12] = b;
    m
}

/// Матрица пресета; None — без фильтра.
pub fn color_matrix(preset: u8) -> Option<M5> {
    Some(match preset {
        1 => saturation(1.45),
        2 => mul(&contrast_brightness(1.08, 0.07), &saturation(1.12)),
        3 => mul(&saturation(1.15), &contrast_brightness(1.25, 0.0)),
        4 => mul(&saturation(1.1), &tint(1.08, 1.0, 0.86)),
        5 => mul(&saturation(1.05), &tint(0.9, 1.0, 1.1)),
        6 => mul(&saturation(1.9), &contrast_brightness(1.1, 0.0)),
        7 => saturation(0.0),
        _ => return None,
    })
}

// ---------------- Roblox: разрешённые флаги ----------------

#[derive(Clone, Copy, Default, PartialEq)]
pub struct Rbx {
    /// 0 авто, 1 минимум, 2 средне, 3 максимум
    pub quality: u8,
    /// 0 авто, 1 низкие, 2 средние, 3 высокие
    pub textures: u8,
    /// 0 авто, 1 выкл, 2 — 2×, 3 — 4×
    pub msaa: u8,
    pub no_grass: bool,
    pub gray_sky: bool,
    pub low_detail: bool,
    /// 0 авто, 1 DirectX 11, 2 Vulkan, 3 OpenGL
    pub renderer: u8,
    /// не увеличивать картинку под масштаб Windows (на ноутбуках с 125–150% — заметно больше FPS)
    pub no_dpi: bool,
    /// не пересчитывать освещение (свет «замирает», FPS выше)
    pub pause_light: bool,
    /// настоящий полный экран по Alt+Enter
    pub exclusive_fs: bool,
}

impl Rbx {
    /// «Картошка» — всё на минимум ради FPS.
    pub fn potato() -> Rbx {
        Rbx {
            quality: 1,
            textures: 1,
            msaa: 1,
            no_grass: true,
            gray_sky: true,
            low_detail: true,
            renderer: 0,
            no_dpi: true,
            pause_light: true,
            exclusive_fs: false,
        }
    }
}

/// Все флаги, которыми управляет автокликер (все — из allowlist Roblox).
const OUR_KEYS: [&str; 18] = [
    "FFlagDebugGraphicsPreferD3D11",
    "FFlagDebugGraphicsPreferVulkan",
    "FFlagDebugGraphicsPreferOpenGL",
    "DFFlagDisableDPIScale",
    "DFFlagDebugPauseVoxelizer",
    "FFlagHandleAltEnterFullscreenManually",
    "DFIntDebugFRMQualityLevelOverride",
    "DFFlagTextureQualityOverrideEnabled",
    "DFIntTextureQualityOverride",
    "FIntDebugForceMSAASamples",
    "FIntFRMMinGrassDistance",
    "FIntFRMMaxGrassDistance",
    "FIntGrassMovementReducedMotionFactor",
    "FFlagDebugSkyGray",
    "DFIntCSGLevelOfDetailSwitchingDistance",
    "DFIntCSGLevelOfDetailSwitchingDistanceL12",
    "DFIntCSGLevelOfDetailSwitchingDistanceL23",
    "DFIntCSGLevelOfDetailSwitchingDistanceL34",
];

fn desired(r: &Rbx) -> Vec<(&'static str, String)> {
    let mut v: Vec<(&'static str, String)> = Vec::new();
    match r.quality {
        1 => v.push(("DFIntDebugFRMQualityLevelOverride", "1".into())),
        2 => v.push(("DFIntDebugFRMQualityLevelOverride", "10".into())),
        3 => v.push(("DFIntDebugFRMQualityLevelOverride", "21".into())),
        _ => {}
    }
    let tex = match r.textures {
        1 => Some("0"),
        2 => Some("2"),
        3 => Some("3"),
        _ => None,
    };
    if let Some(t) = tex {
        v.push(("DFFlagTextureQualityOverrideEnabled", "True".into()));
        v.push(("DFIntTextureQualityOverride", t.into()));
    }
    match r.msaa {
        1 => v.push(("FIntDebugForceMSAASamples", "1".into())),
        2 => v.push(("FIntDebugForceMSAASamples", "2".into())),
        3 => v.push(("FIntDebugForceMSAASamples", "4".into())),
        _ => {}
    }
    if r.no_grass {
        v.push(("FIntFRMMinGrassDistance", "0".into()));
        v.push(("FIntFRMMaxGrassDistance", "0".into()));
        v.push(("FIntGrassMovementReducedMotionFactor", "0".into()));
    }
    if r.gray_sky {
        v.push(("FFlagDebugSkyGray", "True".into()));
    }
    if r.low_detail {
        for k in [
            "DFIntCSGLevelOfDetailSwitchingDistance",
            "DFIntCSGLevelOfDetailSwitchingDistanceL12",
            "DFIntCSGLevelOfDetailSwitchingDistanceL23",
            "DFIntCSGLevelOfDetailSwitchingDistanceL34",
        ] {
            v.push((k, "0".into()));
        }
    }
    match r.renderer {
        1 => v.push(("FFlagDebugGraphicsPreferD3D11", "True".into())),
        2 => v.push(("FFlagDebugGraphicsPreferVulkan", "True".into())),
        3 => v.push(("FFlagDebugGraphicsPreferOpenGL", "True".into())),
        _ => {}
    }
    if r.no_dpi {
        v.push(("DFFlagDisableDPIScale", "True".into()));
    }
    if r.pause_light {
        v.push(("DFFlagDebugPauseVoxelizer", "True".into()));
    }
    if r.exclusive_fs {
        v.push(("FFlagHandleAltEnterFullscreenManually", "False".into()));
    }
    v
}

fn env_dir(var: &str) -> Option<PathBuf> {
    std::env::var_os(var).map(PathBuf::from)
}

const STRAPS: [&str; 4] = ["Bloxstrap", "Fishstrap", "Voidstrap", "Froststrap"];

/// Папки модов лаунчеров (Bloxstrap\Modifications и т.п.), которые есть на ПК.
/// Лаунчер при запуске сверяет файлы игры и кладёт поверх них свои моды — туда же кладём текстуры.
pub fn mod_dirs() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Some(la) = env_dir("LOCALAPPDATA") {
        for s in STRAPS {
            let d = la.join(s);
            if d.is_dir() {
                v.push(d.join("Modifications"));
            }
        }
    }
    v
}

/// Все ClientAppSettings.json, которые читает Roblox на этом ПК:
/// <Versions>\<версия>\ClientSettings\ — у самого Roblox и у Bloxstrap/Fishstrap,
/// плюс Modifications\ClientSettings у бутстрапперов (они копируют его при запуске).
fn targets(running: Option<&Path>) -> Vec<PathBuf> {
    let mut version_roots: Vec<PathBuf> = Vec::new();
    for var in ["LOCALAPPDATA", "ProgramFiles(x86)", "ProgramFiles"] {
        if let Some(d) = env_dir(var) {
            version_roots.push(d.join("Roblox").join("Versions"));
        }
    }
    let local = env_dir("LOCALAPPDATA");
    if let Some(l) = &local {
        for s in STRAPS {
            version_roots.push(l.join(s).join("Versions"));
        }
    }
    let mut out: Vec<PathBuf> = Vec::new();
    // Roblox из Microsoft Store / приложения Xbox (GDK): X:\XboxGames\Roblox\Content
    for d in xbox_dirs() {
        out.push(d.join("ClientSettings").join("ClientAppSettings.json"));
    }
    for root in version_roots {
        let Ok(rd) = std::fs::read_dir(&root) else { continue };
        for e in rd.flatten() {
            let dir = e.path();
            if dir.join("RobloxPlayerBeta.exe").is_file() {
                out.push(dir.join("ClientSettings").join("ClientAppSettings.json"));
            }
        }
    }
    if let Some(l) = &local {
        for s in STRAPS {
            let d = l.join(s);
            if d.is_dir() {
                out.push(d.join("Modifications").join("ClientSettings").join("ClientAppSettings.json"));
            }
        }
    }
    if let Some(exe) = running {
        if let Some(dir) = exe.parent() {
            let f = dir.join("ClientSettings").join("ClientAppSettings.json");
            if !out.iter().any(|p| p.eq(&f)) {
                out.push(f);
            }
        }
    }
    out
}

/// Папки Roblox из Microsoft Store / Xbox (GDK) на всех дисках: X:\XboxGames\Roblox\Content.
pub fn xbox_dirs() -> Vec<PathBuf> {
    (b'C'..=b'Z')
        .map(|d| PathBuf::from(format!("{}:\\XboxGames\\Roblox\\Content", d as char)))
        .filter(|p| p.join("RobloxPlayerBeta.exe").is_file())
        .collect()
}

pub fn is_xbox(p: &Path) -> bool {
    p.to_string_lossy().to_lowercase().contains("\\xboxgames\\")
}

/// Все установленные RobloxPlayerBeta.exe (у Roblox и у Bloxstrap/Fishstrap) + запущенный.
pub fn roblox_exes(running: Option<&Path>) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = targets(running)
        .into_iter()
        .filter(|f| !f.to_string_lossy().contains("Modifications"))
        .filter_map(|f| Some(f.parent()?.parent()?.join("RobloxPlayerBeta.exe")))
        .filter(|e| e.is_file())
        .collect();
    v.sort();
    v.dedup();
    v
}

/// Самый свежий установленный RobloxPlayerBeta.exe (чтобы запустить Roblox, если он закрыт).
pub fn installed_exe() -> Option<PathBuf> {
    let mut best: Option<(SystemTime, PathBuf)> = None;
    for f in targets(None) {
        // Xbox-версию напрямую не запустить (её запускает только приложение Xbox)
        if f.to_string_lossy().contains("Modifications") || is_xbox(&f) {
            continue;
        }
        let Some(dir) = f.parent().and_then(|d| d.parent()) else { continue };
        let exe = dir.join("RobloxPlayerBeta.exe");
        let t = std::fs::metadata(&exe).and_then(|m| m.modified()).unwrap_or(UNIX_EPOCH);
        if best.as_ref().map_or(true, |(bt, _)| t > *bt) {
            best = Some((t, exe));
        }
    }
    best.map(|(_, p)| p)
}

/// Есть ли Roblox на этом ПК вообще.
pub fn roblox_installed(running: Option<&Path>) -> bool {
    targets(running).iter().any(|p| !p.to_string_lossy().contains("Modifications"))
}

/// Записать (слить) наши флаги во все файлы. Чужие флаги в файле не трогаем.
/// Возвращает (сколько файлов обновлено/уже в порядке, сколько ошибок).
pub fn apply(r: &Rbx, running: Option<&Path>) -> (usize, usize) {
    let want = desired(r);
    let mut ok = 0usize;
    let mut err = 0usize;
    for file in targets(running) {
        let mut map = std::fs::read_to_string(&file)
            .ok()
            .and_then(|t| serde_json::from_str::<serde_json::Value>(t.trim_start_matches('\u{feff}')).ok())
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default();
        let before = map.clone();
        for k in OUR_KEYS.iter() {
            map.remove(*k);
        }
        for (k, v) in &want {
            map.insert(k.to_string(), serde_json::Value::String(v.clone()));
        }
        if map == before && file.is_file() {
            ok += 1;
            continue;
        }
        if map.is_empty() && !file.is_file() {
            ok += 1;
            continue;
        }
        let text = serde_json::to_string_pretty(&serde_json::Value::Object(map)).unwrap_or_else(|_| "{}".into());
        let res = file
            .parent()
            .map(std::fs::create_dir_all)
            .unwrap_or(Ok(()))
            .and_then(|_| std::fs::write(&file, text));
        if res.is_ok() {
            ok += 1;
        } else {
            err += 1;
        }
    }
    (ok, err)
}

/// Прочитать файлы обратно и посчитать, сколько наших настроек реально на месте (честная проверка).
/// Возвращает (найдено, всего) по самому плохому файлу.
pub fn verify(r: &Rbx, running: Option<&Path>) -> (usize, usize) {
    let want: Vec<(String, String)> = desired(r).into_iter().map(|(k, v)| (k.to_string(), v)).collect();
    let total = want.len();
    if total == 0 {
        return (0, 0);
    }
    let mut worst = usize::MAX;
    for f in targets(running) {
        let map = std::fs::read_to_string(&f)
            .ok()
            .and_then(|t| serde_json::from_str::<serde_json::Value>(t.trim_start_matches('\u{feff}')).ok())
            .and_then(|v| v.as_object().cloned());
        let mut cur = 0usize;
        if let Some(m) = map {
            for (k, v) in &want {
                let hit = m.get(k).and_then(|x| x.as_str()).map(|x| x == v.as_str()).unwrap_or(false);
                if hit {
                    cur += 1;
                }
            }
        }
        worst = worst.min(cur);
    }
    if worst == usize::MAX { (0, total) } else { (worst, total) }
}

/// Что сейчас с настройками у ЗАПУЩЕННОГО Roblox — понятным языком.
/// None — Roblox не запущен (тогда показываем результат последней записи).
pub fn rbx_state(r: &Rbx, run: &Running) -> Option<(bool, String)> {
    if !run.is_roblox() {
        return None;
    }
    let Some(exe) = &run.roblox_exe else {
        return Some((false, "Roblox запущен, но Windows не показывает, откуда — запусти автокликер от администратора.".into()));
    };
    let p = exe.to_string_lossy().to_lowercase();
    if p.contains("\\windowsapps\\") || p.ends_with("windows10universal.exe") {
        return Some((
            false,
            "Это Roblox из Microsoft Store — в нём настройки менять нельзя. Поставь Roblox с сайта roblox.com.".into(),
        ));
    }
    let Some(dir) = exe.parent() else { return None };
    let file = dir.join("ClientSettings").join("ClientAppSettings.json");
    let map = std::fs::read_to_string(&file)
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(t.trim_start_matches('\u{feff}')).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    let want = desired(r);
    let has_all = want.iter().all(|(k, v)| map.get(*k).and_then(|x| x.as_str()) == Some(v.as_str()));
    let extra = OUR_KEYS.iter().any(|k| map.contains_key(*k) && !want.iter().any(|(w, _)| w == k));
    if !has_all || extra {
        return Some((false, "Настройки ещё не записаны для этого Roblox — подожди пару секунд.".into()));
    }
    let written = std::fs::metadata(&file).and_then(|m| m.modified()).ok();
    match (run.roblox_started, written) {
        (Some(st), Some(w)) if st < w => Some((
            false,
            "Roblox запущен ДО изменения — выйди из Roblox полностью и зайди снова, тогда применится.".into(),
        )),
        _ if want.is_empty() => Some((true, "Roblox запущен со своими обычными настройками.".into())),
        _ => Some((true, "✓ Roblox запущен с этими настройками — всё применилось.".into())),
    }
}
