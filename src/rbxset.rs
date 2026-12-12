//! Настройки самого Roblox и его картинки — только то, что Roblox и так хранит у тебя на диске.
//! • Лимит FPS: %LOCALAPPDATA%\Roblox\GlobalBasicSettings_13.xml, <int name="FramerateCap"> — это то же,
//!   что «Esc → Настройки → Максимальная частота кадров». Пишем, только пока Roblox закрыт
//!   (он перезаписывает файл при выходе). Прежнее значение запоминаем и возвращаем.
//! • Свой курсор: картинки курсора в папке версии Roblox (content\textures\Cursors…) — так же делает
//!   Bloxstrap. Это меняет только картинку у тебя на экране; оригиналы сохраняем рядом и возвращаем.

use std::path::{Path, PathBuf};

use crate::gfx::Img;

fn our_dir() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("AutoClicker"))
}

/// Все файлы GlobalBasicSettings_N.xml (обычный Roblox и из Microsoft Store), самый новый номер.
fn settings_files() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Some(la) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) else { return out };
    let mut dirs = vec![la.join("Roblox")];
    if let Ok(rd) = std::fs::read_dir(la.join("Packages")) {
        for e in rd.flatten() {
            if e.file_name().to_string_lossy().to_uppercase().starts_with("ROBLOXCORPORATION.ROBLOX") {
                dirs.push(e.path().join("LocalState"));
            }
        }
    }
    for d in dirs {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        let mut best: Option<(u32, PathBuf)> = None;
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if let Some(num) = n.strip_prefix("GlobalBasicSettings_").and_then(|r| r.strip_suffix(".xml")) {
                if let Ok(v) = num.parse::<u32>() {
                    if best.as_ref().map_or(true, |(b, _)| v > *b) {
                        best = Some((v, e.path()));
                    }
                }
            }
        }
        if let Some((_, p)) = best {
            out.push(p);
        }
    }
    out
}

/// Графика в настройках самого Roblox (Esc → Настройки): 0 — авто, 1..10 — деления.
pub fn saved_quality() -> Option<u32> {
    const Q: &str = "name=\"SavedQualityLevel\">";
    for f in settings_files() {
        let Ok(text) = std::fs::read_to_string(&f) else { continue };
        if let Some(i) = text.find(Q) {
            let v: String = text[i + Q.len()..].chars().take_while(|c| *c != '<').collect();
            if let Ok(n) = v.trim().parse::<u32>() {
                return Some(n);
            }
        }
    }
    None
}

const KEY: &str = "name=\"FramerateCap\">";

fn read_cap(text: &str) -> Option<i32> {
    let i = text.find(KEY)? + KEY.len();
    let v: String = text[i..].chars().take_while(|c| *c != '<').collect();
    v.trim().parse().ok()
}

fn write_cap(text: &str, cap: Option<i32>) -> Option<String> {
    if let Some(i) = text.find(KEY) {
        let start = i + KEY.len();
        let end = start + text[start..].find('<')?;
        // убрать элемент целиком, если значения раньше не было
        return Some(match cap {
            Some(c) => format!("{}{}{}", &text[..start], c, &text[end..]),
            None => {
                let ls = text[..i].rfind('<')?;
                let le = end + text[end..].find('>')? + 1;
                format!("{}{}", &text[..ls], &text[le..])
            }
        });
    }
    let c = cap?;
    let item = text.find("class=\"UserGameSettings\"")?;
    let props = item + text[item..].find("<Properties>")? + "<Properties>".len();
    Some(format!("{}\n\t\t\t<int name=\"FramerateCap\">{}</int>{}", &text[..props], c, &text[props..]))
}

/// Прежнее значение (до нас): "-" — элемента не было.
fn prev_file() -> Option<PathBuf> {
    Some(our_dir()?.join("fpscap_prev.txt"))
}

/// Поставить лимит FPS. Ok(сколько файлов поменяли) / Err(почему нет).
pub fn set_fps_cap(cap: i32) -> Result<usize, String> {
    if crate::boost::roblox_running() {
        return Err("Roblox открыт — лимит FPS поставлю, когда закроешь Roblox (или нажми «Перезапустить Roblox»).".into());
    }
    let files = settings_files();
    if files.is_empty() {
        return Err("Файл настроек Roblox ещё не создан — зайди в Roblox один раз.".into());
    }
    let mut n = 0;
    for f in files {
        let Ok(text) = std::fs::read_to_string(&f) else { continue };
        let cur = read_cap(&text);
        if cur == Some(cap) {
            n += 1;
            continue;
        }
        if std::fs::metadata(&f).map(|m| m.permissions().readonly()).unwrap_or(false) {
            continue; // файл закреплён (например, Bloxstrap) — не трогаем
        }
        if let Some(pf) = prev_file() {
            if !pf.exists() {
                let _ = std::fs::create_dir_all(pf.parent().unwrap_or(Path::new(".")));
                let _ = std::fs::write(&pf, cur.map_or("-".to_string(), |c| c.to_string()));
            }
        }
        if let Some(new) = write_cap(&text, Some(cap)) {
            if std::fs::write(&f, new).is_ok() {
                n += 1;
            }
        }
    }
    if n == 0 {
        Err("Не получилось записать настройки Roblox.".into())
    } else {
        Ok(n)
    }
}

/// Вернуть лимит FPS, какой был до нас.
pub fn restore_fps_cap() -> bool {
    let Some(pf) = prev_file() else { return true };
    let Ok(prev) = std::fs::read_to_string(&pf) else { return true };
    if crate::boost::roblox_running() {
        return false;
    }
    let cap = prev.trim().parse::<i32>().ok();
    for f in settings_files() {
        if let Ok(text) = std::fs::read_to_string(&f) {
            if let Some(new) = write_cap(&text, cap) {
                let _ = std::fs::write(&f, new);
            }
        }
    }
    let _ = std::fs::remove_file(pf);
    true
}

/// Сейчас стоит в Roblox (для подписи).
pub fn current_cap() -> Option<i32> {
    settings_files().first().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| read_cap(&t))
}

// ---------------- другие настройки самого Roblox (тот же файл) ----------------
// То же, что игрок сам ставит в «Esc → Настройки»: меньше движения, прозрачность меню, размер текста.

fn prop_key(name: &str) -> String {
    format!("name=\"{name}\">")
}

fn read_prop(text: &str, name: &str) -> Option<String> {
    let k = prop_key(name);
    let i = text.find(&k)? + k.len();
    Some(text[i..].chars().take_while(|c| *c != '<').collect::<String>().trim().to_string())
}

fn write_prop(text: &str, kind: &str, name: &str, val: Option<&str>) -> Option<String> {
    let k = prop_key(name);
    if let Some(i) = text.find(&k) {
        let start = i + k.len();
        let end = start + text[start..].find('<')?;
        return Some(match val {
            Some(v) => format!("{}{}{}", &text[..start], v, &text[end..]),
            None => {
                let ls = text[..i].rfind('<')?;
                let le = end + text[end..].find('>')? + 1;
                format!("{}{}", &text[..ls], &text[le..])
            }
        });
    }
    let v = val?;
    let item = text.find("class=\"UserGameSettings\"")?;
    let props = item + text[item..].find("<Properties>")? + "<Properties>".len();
    Some(format!("{}\n\t\t\t<{kind} name=\"{name}\">{v}</{kind}>{}", &text[..props], &text[props..]))
}

fn prop_prev_file(name: &str) -> Option<PathBuf> {
    Some(our_dir()?.join(format!("gbs_prev_{name}.txt")))
}

/// Записать настройки Roblox: (тип, имя, значение; None — вернуть, как было до нас).
/// Только пока Roblox закрыт (он перезаписывает файл при выходе). Ok(сколько файлов).
pub fn sync_props(want: &[(&str, &str, Option<String>)]) -> Result<usize, String> {
    if want.is_empty() {
        return Ok(0);
    }
    if crate::boost::roblox_running() {
        return Err("Roblox открыт — поставлю, когда закроешь Roblox (или нажми «Перезапустить Roblox»).".into());
    }
    let files = settings_files();
    if files.is_empty() {
        return Err("Файл настроек Roblox ещё не создан — зайди в Roblox один раз.".into());
    }
    let mut n = 0;
    for f in &files {
        let Ok(mut text) = std::fs::read_to_string(f) else { continue };
        if std::fs::metadata(f).map(|m| m.permissions().readonly()).unwrap_or(false) {
            continue; // файл закреплён «только чтение» — не трогаем
        }
        let orig = text.clone();
        for (kind, name, val) in want {
            let Some(pf) = prop_prev_file(name) else { continue };
            match val {
                Some(v) => {
                    if !pf.exists() {
                        let _ = std::fs::create_dir_all(pf.parent().unwrap_or(Path::new(".")));
                        let _ = std::fs::write(&pf, read_prop(&text, name).unwrap_or_else(|| "-".into()));
                    }
                    if read_prop(&text, name).as_deref() != Some(v.as_str()) {
                        if let Some(t) = write_prop(&text, kind, name, Some(v.as_str())) {
                            text = t;
                        }
                    }
                }
                None => {
                    let Ok(prev) = std::fs::read_to_string(&pf) else { continue };
                    let prev = prev.trim();
                    let pv = if prev == "-" { None } else { Some(prev) };
                    if let Some(t) = write_prop(&text, kind, name, pv) {
                        text = t;
                    }
                }
            }
        }
        if text == orig || std::fs::write(f, &text).is_ok() {
            n += 1;
        }
    }
    if n > 0 {
        // вернули «как было» — прежние значения больше не нужны
        for (_, name, val) in want {
            if val.is_none() {
                if let Some(pf) = prop_prev_file(name) {
                    let _ = std::fs::remove_file(pf);
                }
            }
        }
        Ok(n)
    } else {
        Err("Не получилось записать настройки Roblox.".into())
    }
}

/// Значение настройки Roblox сейчас (для отчёта).
pub fn prop_now(name: &str) -> Option<String> {
    settings_files().first().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| read_prop(&t, name))
}

/// Есть ли что вернуть (мы меняли эту настройку).
pub fn prop_changed(name: &str) -> bool {
    prop_prev_file(name).map_or(false, |p| p.exists())
}

// ---------------- свой курсор ----------------

const ORIG: &str = ".autoclicker-orig";

/// (путь внутри папки версии, размер картинки)
const CURSORS: [(&str, i32); 3] = [
    ("content\\textures\\Cursors\\KeyboardMouse\\ArrowFarCursor.png", 64),
    ("content\\textures\\Cursors\\KeyboardMouse\\ArrowCursor.png", 64),
    ("content\\textures\\MouseLockedCursor.png", 32),
];

fn png_bytes(img: &Img, side: i32) -> Option<Vec<u8>> {
    let inner = side * 7 / 8;
    let f = img.fit(inner, inner);
    let mut rgba = vec![0u8; (side * side * 4) as usize];
    let (ox, oy) = ((side - f.w) / 2, (side - f.h) / 2);
    for y in 0..f.h {
        for x in 0..f.w {
            let p = f.px[(y * f.w + x) as usize];
            let i = (((y + oy) * side + x + ox) * 4) as usize;
            rgba[i] = (p & 0xFF) as u8;
            rgba[i + 1] = ((p >> 8) & 0xFF) as u8;
            rgba[i + 2] = ((p >> 16) & 0xFF) as u8;
            rgba[i + 3] = (p >> 24) as u8;
        }
    }
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, side as u32, side as u32);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut w = enc.write_header().ok()?;
        w.write_image_data(&rgba).ok()?;
    }
    Some(out)
}

fn orig_of(p: &Path) -> PathBuf {
    let mut s = p.as_os_str().to_os_string();
    s.push(ORIG);
    PathBuf::from(s)
}

/// Поставить картинку курсором во всех установленных версиях Roblox. Возвращает число версий.
pub fn set_cursor(img: &Img, exes: &[PathBuf]) -> usize {
    let mut n = 0;
    for exe in exes {
        let Some(dir) = exe.parent() else { continue };
        let mut ok = false;
        for (rel, side) in CURSORS {
            let p = dir.join(rel);
            if !p.parent().map_or(false, |d| d.is_dir()) {
                continue;
            }
            let o = orig_of(&p);
            if p.exists() && !o.exists() && std::fs::copy(&p, &o).is_err() {
                continue;
            }
            if let Some(bytes) = png_bytes(img, side) {
                if std::fs::write(&p, bytes).is_ok() {
                    ok = true;
                }
            }
        }
        if ok {
            n += 1;
        }
    }
    n
}

/// Есть ли уже наш курсор в этой версии (чтобы после обновления Roblox поставить снова).
pub fn cursor_missing(exes: &[PathBuf]) -> bool {
    exes.iter().any(|e| {
        e.parent()
            .map(|d| {
                let p = d.join(CURSORS[0].0);
                p.parent().map_or(false, |x| x.is_dir()) && !orig_of(&p).exists()
            })
            .unwrap_or(false)
    })
}

/// Вернуть родной курсор Roblox.
pub fn restore_cursor(exes: &[PathBuf]) {
    for exe in exes {
        let Some(dir) = exe.parent() else { continue };
        for (rel, _) in CURSORS {
            let p = dir.join(rel);
            let o = orig_of(&p);
            if o.exists() && std::fs::copy(&o, &p).is_ok() {
                let _ = std::fs::remove_file(&o);
            }
        }
    }
}
