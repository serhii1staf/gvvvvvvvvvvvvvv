//! «Оформление Roblox»: шрифт и цвет значков интерфейса — только файлы в папке Roblox на твоём ПК
//! (как моды Bloxstrap «Свой шрифт»). Это не мод клиента: exe и память Roblox не трогаем, бана нет.
//! Оригиналы сохраняем рядом (*.autoclicker-orig) и возвращаем по первой просьбе.
//!
//! • Шрифт: content\fonts\families\*.json — у каждого семейства в "assetId" путь к файлу шрифта.
//!   Направляем все семейства на выбранный шрифт (из тех, что уже лежат в Roblox, или свой TTF/OTF).
//! • Значки: ExtraContent\LuaPackages\…\FoundationImages\SpriteSheets\img_set_*.png — белые значки
//!   меню и верхней панели. Перекрашиваем белые/серые пиксели в выбранный цвет.

use std::path::{Path, PathBuf};

const ORIG: &str = ".autoclicker-orig";
const NEW: &str = ".autoclicker-new";
const FAMILIES: &str = "content\\fonts\\families";
const FONTS: &str = "content\\fonts";
const SPRITES: &str = "ExtraContent\\LuaPackages\\Packages\\_Index\\FoundationImages\\FoundationImages\\SpriteSheets";
const CUSTOM: &str = "AutoClickerFont";

/// Готовые шрифты, которые уже лежат в Roblox: (id, подпись, обычный, жирный, имя для Windows).
/// Все — с русскими буквами.
pub const FONT_PRESETS: [(&str, &str, &str, &str, &str); 6] = [
    ("montserrat", "Montserrat", "Montserrat-Regular.ttf", "Montserrat-Bold.ttf", "Montserrat"),
    ("ubuntu", "Ubuntu", "Ubuntu-Regular.ttf", "Ubuntu-Regular.ttf", "Ubuntu"),
    ("oswald", "Узкий", "Oswald-Regular.ttf", "Oswald-Bold.ttf", "Oswald"),
    ("jura", "Техно", "Jura-Regular.ttf", "Jura-Regular.ttf", "Jura"),
    ("pixel", "Пиксели", "PressStart2P-Regular.ttf", "PressStart2P-Regular.ttf", "Press Start 2P"),
    ("serif", "С засечками", "Merriweather-Regular.ttf", "Merriweather-Regular.ttf", "Merriweather"),
];

/// Цвета значков: (id, подпись, цвет 0xRRGGBB).
pub const TINTS: [(&str, &str, u32); 7] = [
    ("blue", "Голубой", 0x4FA8FF),
    ("green", "Зелёный", 0x3DDC6E),
    ("pink", "Розовый", 0xFF6FB8),
    ("gold", "Золотой", 0xFFC531),
    ("red", "Красный", 0xFF4A4A),
    ("purple", "Фиолет.", 0xA77BFF),
    ("cyan", "Бирюза", 0x22E3D3),
];

fn with_suffix(p: &Path, suf: &str) -> PathBuf {
    let mut s = p.as_os_str().to_os_string();
    s.push(suf);
    PathBuf::from(s)
}

fn list(dir: &Path, ext: &str) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().map_or(false, |x| x.eq_ignore_ascii_case(ext)))
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// Сохранить оригинал (один раз) и вернуть путь к нему.
fn backup(p: &Path) -> Option<PathBuf> {
    let o = with_suffix(p, ORIG);
    if !o.exists() {
        std::fs::copy(p, &o).ok()?;
    }
    Some(o)
}

fn restore_dir(dir: &Path) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let o = e.path();
        let name = o.to_string_lossy().to_string();
        if let Some(p) = name.strip_suffix(ORIG) {
            if std::fs::copy(&o, p).is_ok() {
                let _ = std::fs::remove_file(&o);
            }
        }
    }
}

// ---------------- шрифт ----------------

pub fn font_name(src: &str) -> String {
    FONT_PRESETS
        .iter()
        .find(|f| f.0 == src)
        .map(|f| f.1.to_string())
        .unwrap_or_else(|| Path::new(src).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default())
}

/// Файл готового шрифта на этом ПК (для предпросмотра в окне программы).
pub fn font_file(id: &str) -> Option<PathBuf> {
    let f = FONT_PRESETS.iter().find(|f| f.0 == id)?;
    crate::rbxtex::roots().into_iter().map(|r| r.join(FONTS).join(f.2)).find(|p| p.is_file())
}

/// Поставить шрифт во все версии Roblox: `src` — id готового или путь к своему TTF/OTF.
pub fn apply_font(src: &str) -> Result<usize, String> {
    let preset = FONT_PRESETS.iter().find(|f| f.0 == src);
    let custom = if preset.is_none() {
        let b = std::fs::read(src).map_err(|e| format!("файл не открылся: {e}"))?;
        let ok = b.len() > 12 && (b.starts_with(&[0, 1, 0, 0]) || b.starts_with(b"OTTO") || b.starts_with(b"true"));
        if !ok {
            return Err("это не шрифт TTF/OTF".into());
        }
        if b.len() > 30 << 20 {
            return Err("шрифт больше 30 МБ".into());
        }
        let ext = if b.starts_with(b"OTTO") { "otf" } else { "ttf" };
        Some((b, ext))
    } else {
        None
    };
    let roots = crate::rbxtex::roots();
    if roots.is_empty() {
        return Err("Roblox не найден на этом ПК".into());
    }
    let mut n = 0;
    let mut last = "в этой версии Roblox нет папки шрифтов".to_string();
    for r in &roots {
        let fam = r.join(FAMILIES);
        if !fam.is_dir() {
            continue;
        }
        let (reg, bold) = match (preset, &custom) {
            (Some(p), _) => {
                if !r.join(FONTS).join(p.2).is_file() {
                    last = format!("в этой версии Roblox нет шрифта {}", p.1);
                    continue;
                }
                let b = if r.join(FONTS).join(p.3).is_file() { p.3 } else { p.2 };
                (format!("rbxasset://fonts/{}", p.2), format!("rbxasset://fonts/{b}"))
            }
            (None, Some((bytes, ext))) => {
                let dest = r.join(FONTS).join(format!("{CUSTOM}.{ext}"));
                for e in ["ttf", "otf"] {
                    let old = r.join(FONTS).join(format!("{CUSTOM}.{e}"));
                    if e != *ext && with_suffix(&old, NEW).exists() {
                        let _ = std::fs::remove_file(&old);
                        let _ = std::fs::remove_file(with_suffix(&old, NEW));
                    }
                }
                if std::fs::write(&dest, bytes).is_err() {
                    last = "Windows не дала записать шрифт — закрой Roblox и попробуй снова".into();
                    continue;
                }
                let _ = std::fs::write(with_suffix(&dest, NEW), b"AutoClicker");
                let a = format!("rbxasset://fonts/{CUSTOM}.{ext}");
                (a.clone(), a)
            }
            _ => continue,
        };
        let mut changed = 0;
        for j in list(&fam, "json") {
            let file = j.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            // запасной шрифт для китайских/японских букв не трогаем
            if file.contains("Fallback") || with_suffix(&j, NEW).exists() {
                continue;
            }
            let Some(o) = backup(&j) else { continue };
            let Ok(text) = std::fs::read_to_string(&o) else { continue };
            let Ok(mut v) = serde_json::from_str::<serde_json::Value>(text.trim_start_matches('\u{feff}')) else { continue };
            let Some(faces) = v.get_mut("faces").and_then(|f| f.as_array_mut()) else { continue };
            for face in faces.iter_mut() {
                let w = face.get("weight").and_then(|w| w.as_u64()).unwrap_or(400);
                if let Some(obj) = face.as_object_mut() {
                    obj.insert("assetId".into(), serde_json::Value::String(if w >= 600 { bold.clone() } else { reg.clone() }));
                }
            }
            if let Ok(out) = serde_json::to_string_pretty(&v) {
                if std::fs::write(&j, out).is_ok() {
                    changed += 1;
                }
            }
        }
        // Шрифты, которых нет в папке (Roblox берёт их с сервера, например Gotham у старых игр), —
        // свой файл семейства с нашим шрифтом. Помечаем как наш: «Вернуть» его удалит.
        for (file, family) in EXTRA_FAMILIES {
            let j = fam.join(file);
            if j.exists() && !with_suffix(&j, NEW).exists() {
                continue;
            }
            let faces: Vec<serde_json::Value> = [("Light", 300), ("Regular", 400), ("Medium", 500), ("SemiBold", 600), ("Bold", 700), ("Heavy", 900)]
                .iter()
                .map(|(nm, w)| {
                    serde_json::json!({
                        "name": nm,
                        "weight": w,
                        "style": "normal",
                        "assetId": if *w >= 600 { bold.clone() } else { reg.clone() },
                    })
                })
                .collect();
            let v = serde_json::json!({ "name": family, "faces": faces });
            if let Ok(out) = serde_json::to_string_pretty(&v) {
                if std::fs::write(&j, out).is_ok() {
                    let _ = std::fs::write(with_suffix(&j, NEW), b"AutoClicker");
                }
            }
        }
        if changed > 0 {
            n += 1;
        } else {
            last = "Windows не дала изменить файлы шрифтов — закрой Roblox и попробуй снова".into();
        }
    }
    if n == 0 {
        Err(last)
    } else {
        Ok(n)
    }
}

/// Семейства, которых нет в папке Roblox, — создаём свои (файл, имя).
const EXTRA_FAMILIES: [(&str, &str); 1] = [("GothamSSm.json", "Gotham SSm")];

/// Вернуть родные шрифты Roblox.
pub fn restore_font() {
    for r in crate::rbxtex::roots() {
        for (file, _) in EXTRA_FAMILIES {
            let j = r.join(FAMILIES).join(file);
            let m = with_suffix(&j, NEW);
            if m.exists() {
                let _ = std::fs::remove_file(&j);
                let _ = std::fs::remove_file(&m);
            }
        }
        restore_dir(&r.join(FAMILIES));
        for e in ["ttf", "otf"] {
            let p = r.join(FONTS).join(format!("{CUSTOM}.{e}"));
            let m = with_suffix(&p, NEW);
            if m.exists() {
                let _ = std::fs::remove_file(&p);
                let _ = std::fs::remove_file(&m);
            }
        }
    }
}

/// Roblox обновился (новая папка версии без нашего шрифта) — надо поставить снова.
pub fn font_missing() -> bool {
    crate::rbxtex::roots().iter().any(|r| {
        let j = r.join(FAMILIES).join("BuilderSans.json");
        j.is_file() && !with_suffix(&j, ORIG).exists()
    })
}

// ---------------- цвет значков ----------------

pub fn tint_name(id: &str) -> &'static str {
    TINTS.iter().find(|t| t.0 == id).map(|t| t.1).unwrap_or("?")
}

fn decode_rgba(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(bytes));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut r = dec.read_info().ok()?;
    let mut buf = vec![0u8; r.output_buffer_size()];
    let fi = r.next_frame(&mut buf).ok()?;
    let data = &buf[..fi.buffer_size()];
    let rgba: Vec<u8> = match fi.color_type {
        png::ColorType::Rgba => data.to_vec(),
        png::ColorType::Rgb => data.chunks_exact(3).flat_map(|c| [c[0], c[1], c[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => data.chunks_exact(2).flat_map(|c| [c[0], c[0], c[0], c[1]]).collect(),
        png::ColorType::Grayscale => data.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        _ => return None,
    };
    (rgba.len() >= (fi.width * fi.height * 4) as usize).then_some((fi.width, fi.height, rgba))
}

fn encode_rgba(w: u32, h: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut wr = enc.write_header().ok()?;
        wr.write_image_data(rgba).ok()?;
    }
    Some(out)
}

/// Белые и серые пиксели → оттенки выбранного цвета (цветные значки, вроде Robux, не трогаем).
pub fn tint_pixels(rgba: &mut [u8], c: u32) {
    let (tr, tg, tb) = (((c >> 16) & 255) as u32, ((c >> 8) & 255) as u32, (c & 255) as u32);
    for p in rgba.chunks_exact_mut(4) {
        if p[3] == 0 {
            continue;
        }
        let (r, g, b) = (p[0] as u32, p[1] as u32, p[2] as u32);
        let mx = r.max(g).max(b);
        let mn = r.min(g).min(b);
        if mx < 120 || mx - mn > 40 {
            continue;
        }
        let l = (r + g + b) / 3;
        p[0] = (tr * l / 255) as u8;
        p[1] = (tg * l / 255) as u8;
        p[2] = (tb * l / 255) as u8;
    }
}

/// Перекрасить значки во всех версиях Roblox. Ok(сколько картинок).
pub fn apply_tint(id: &str) -> Result<usize, String> {
    let c = TINTS.iter().find(|t| t.0 == id).map(|t| t.2).ok_or("неизвестный цвет")?;
    let roots = crate::rbxtex::roots();
    if roots.is_empty() {
        return Err("Roblox не найден на этом ПК".into());
    }
    let mut n = 0;
    let mut last = "в этой версии Roblox нет картинок значков (ExtraContent)".to_string();
    for r in &roots {
        let dir = r.join(SPRITES);
        for p in list(&dir, "png") {
            let Some(o) = backup(&p) else {
                last = "не получилось сохранить оригинал — закрой Roblox и попробуй снова".into();
                continue;
            };
            let Ok(bytes) = std::fs::read(&o) else { continue };
            let Some((w, h, mut rgba)) = decode_rgba(&bytes) else { continue };
            tint_pixels(&mut rgba, c);
            let Some(out) = encode_rgba(w, h, &rgba) else { continue };
            match std::fs::write(&p, out) {
                Ok(()) => n += 1,
                Err(e) => last = format!("Windows не дала записать ({e}) — закрой Roblox и попробуй снова"),
            }
        }
    }
    if n == 0 {
        Err(last)
    } else {
        Ok(n)
    }
}

pub fn restore_tint() {
    for r in crate::rbxtex::roots() {
        restore_dir(&r.join(SPRITES));
    }
}

pub fn tint_missing() -> bool {
    crate::rbxtex::roots().iter().any(|r| {
        let p = r.join(SPRITES).join("img_set_1x_1.png");
        p.is_file() && !with_suffix(&p, ORIG).exists()
    })
}

/// Есть ли в установленном Roblox, что перекрашивать / какие шрифты менять.
pub fn available() -> (bool, bool) {
    let roots = crate::rbxtex::roots();
    let fonts = roots.iter().any(|r| r.join(FAMILIES).is_dir());
    let icons = roots.iter().any(|r| r.join(SPRITES).join("img_set_1x_1.png").is_file());
    (fonts, icons)
}

/// Для отчёта.
pub fn diag() -> String {
    use std::fmt::Write;
    let mut o = String::new();
    for r in crate::rbxtex::roots() {
        let j = r.join(FAMILIES).join("BuilderSans.json");
        let font = if !j.is_file() {
            "нет файла".to_string()
        } else if with_suffix(&j, ORIG).exists() {
            let t = std::fs::read_to_string(&j).unwrap_or_default();
            let a = t.find("rbxasset://fonts/").map(|i| t[i + 17..].chars().take_while(|c| *c != '"').collect::<String>());
            format!("НАШ → {}", a.unwrap_or_default())
        } else {
            "родной".into()
        };
        let p = r.join(SPRITES).join("img_set_1x_1.png");
        let icons = if !p.is_file() {
            "нет файла".to_string()
        } else if with_suffix(&p, ORIG).exists() {
            format!("перекрашены ({} картинок)", list(&r.join(SPRITES), "png").len())
        } else {
            "родные".into()
        };
        let _ = writeln!(o, "  {}\r\n    шрифт: {font}; значки: {icons}\r", r.display());
    }
    o
}
