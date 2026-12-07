//! Свои текстуры и звуки Roblox — файлы в папке установленного Roblox на твоём ПК.
//!
//! Так же их меняют моды Bloxstrap и паки вроде «Rivals Dark»: видишь и слышишь только ты,
//! в игру и её память ничего не встраивается, сам клиент Roblox не меняется — это не оверлей.
//!
//! Что Roblox берёт с ПК: текстура пластика, шипов на блоках, небо по умолчанию и стандартные
//! звуки персонажа (тот же список у Fleasion и Bloxstrap). Металл, дерево и другие материалы
//! с конца 2024 года Roblox качает со своих серверов по id и папку не смотрит — в 2.9.3 мы
//! клали туда свои файлы, но толку нет, поэтому 2.9.4 их убирает (`RETIRED`).
//!
//! Безопасность: перед первой заменой оригинал копируется рядом (`.autoclicker-orig`),
//! «Родная»/«Родной» и «Вернуть всё как было» кладут его обратно. Файл, которого у Roblox не
//! было, помечается (`.autoclicker-new`) и при возврате просто удаляется.

use std::path::{Path, PathBuf};

use crate::gfx::Img;

const ORIG: &str = ".autoclicker-orig";
/// Метка в папке Modifications лаунчеров (Bloxstrap и т.п.), что файл положили мы.
const MARK: &str = ".autoclicker";
/// Метка «этого файла у Roblox не было — его создали мы» (при возврате файл удаляется).
const NEW: &str = ".autoclicker-new";

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    /// текстура DDS (пишем DDS того же размера)
    Dds,
    /// материал: файла на ПК может не быть — тогда создаём свой DDS 512×512
    Mat,
    /// небо: 6 граней (DDS — пишем DDS, иначе PNG — Roblox берёт и его)
    Sky,
    /// звук персонажа (mp3/ogg/wav — Roblox узнаёт формат по содержимому)
    Sound,
    /// картинка неба (солнце, луна): у Roblox JPG — кладём настоящий JPEG того же размера
    /// (PNG под именем .jpg Roblox мог не взять — «солнце не меняется»). Рисуется «светом»: чёрное — прозрачное.
    Pic,
}

pub struct Target {
    pub id: &'static str,
    pub name: &'static str,
    pub hint: &'static str,
    pub files: &'static [&'static str],
    pub kind: Kind,
}

macro_rules! tex {
    ($id:literal) => {
        concat!("PlatformContent\\pc\\textures\\", $id, "\\diffuse.dds")
    };
}

macro_rules! mat {
    ($id:literal, $name:literal, $hint:literal) => {
        Target { id: $id, name: $name, hint: $hint, files: &[tex!($id)], kind: Kind::Mat }
    };
}

/// Всё, что можно поменять. Показываем только то, что реально есть в установленном Roblox.
pub const TARGETS: &[Target] = &[
    Target {
        id: "plastic",
        name: "Пластик",
        hint: "Детали из Plastic (оружие, модели): Roblox берёт только светлоту — делает темнее, светлее или гладко. SmoothPlastic не меняется.",
        files: &["PlatformContent\\pc\\textures\\plastic\\diffuse.dds"],
        kind: Kind::Dds,
    },
    Target {
        id: "studs",
        name: "Шипы",
        hint: "Узор «шипов» на верхушках блоков (поверхность Studs, как у LEGO).",
        files: &["PlatformContent\\pc\\textures\\studs.dds"],
        kind: Kind::Dds,
    },
    Target {
        id: "sky",
        name: "Небо",
        hint: "Стандартное небо — только в играх без своего неба (Crossroads). В Warfare Tycoon, MWT, Ground War небо своё — оно не меняется.",
        files: &[
            "PlatformContent\\pc\\textures\\sky\\sky512_bk.tex",
            "PlatformContent\\pc\\textures\\sky\\sky512_dn.tex",
            "PlatformContent\\pc\\textures\\sky\\sky512_ft.tex",
            "PlatformContent\\pc\\textures\\sky\\sky512_lf.tex",
            "PlatformContent\\pc\\textures\\sky\\sky512_rt.tex",
            "PlatformContent\\pc\\textures\\sky\\sky512_up.tex",
            // «комнатное» стандартное небо — та же картинка, чтобы небо было своим везде, где оно стандартное
            "PlatformContent\\pc\\textures\\sky\\indoor512_bk.tex",
            "PlatformContent\\pc\\textures\\sky\\indoor512_dn.tex",
            "PlatformContent\\pc\\textures\\sky\\indoor512_ft.tex",
            "PlatformContent\\pc\\textures\\sky\\indoor512_lf.tex",
            "PlatformContent\\pc\\textures\\sky\\indoor512_rt.tex",
            "PlatformContent\\pc\\textures\\sky\\indoor512_up.tex",
        ],
        kind: Kind::Sky,
    },
    Target {
        id: "sun",
        name: "Солнце",
        hint: "Солнце — почти в любой игре, даже со своим небом (если автор не поставил своё солнце). Форма — плитки, цвет — ниже.",
        files: &["content\\sky\\sun.jpg"],
        kind: Kind::Pic,
    },
    Target {
        id: "moon",
        name: "Луна",
        hint: "Луна ночью — почти в любой игре. Форма — плитки, цвет — ниже; своё фото тоже можно (чёрное — прозрачное).",
        files: &["content\\sky\\moon.jpg"],
        kind: Kind::Pic,
    },
    mat!("metal", "Металл", "Материал Metal: машины, оружие, заборы, двери. Работает в любой игре, где автор не поставил свою текстуру."),
    mat!("wood", "Дерево", "Материал Wood: ящики, мебель, деревья. Работает в любой игре, где автор не поставил свою текстуру."),
    mat!("concrete", "Бетон", "Материал Concrete: стены, дороги, бункеры. Работает в любой игре, где автор не поставил свою текстуру."),
    mat!("brick", "Кирпич", "Материал Brick: дома и стены. Работает в любой игре, где автор не поставил свою текстуру."),
    Target {
        id: "rest",
        name: "Остальные",
        hint: "Сразу все остальные материалы: доски, ржавчина, фольга, рифлёный металл, гранит, мрамор, булыжник, сланец, галька, ткань, трава, песок, лёд, стекло.",
        files: &[
            tex!("woodplanks"),
            tex!("rust"),
            tex!("aluminum"),
            tex!("diamondplate"),
            tex!("granite"),
            tex!("marble"),
            tex!("cobblestone"),
            tex!("slate"),
            tex!("pebble"),
            tex!("fabric"),
            tex!("grass"),
            tex!("sand"),
            tex!("ice"),
            tex!("glass"),
        ],
        kind: Kind::Mat,
    },
    Target {
        id: "s_death",
        name: "Смерть",
        hint: "",
        // uuhhh.mp3 — звук смерти, который ищет сам Roblox, но в папке его нет: свой звук кладём и туда
        files: &["content\\sounds\\oof.ogg", "content\\sounds\\ouch.ogg", "content\\sounds\\uuhhh.mp3"],
        kind: Kind::Sound,
    },
    Target { id: "s_jump", name: "Прыжок", hint: "", files: &["content\\sounds\\action_jump.mp3"], kind: Kind::Sound },
    Target { id: "s_land", name: "Приземление", hint: "", files: &["content\\sounds\\action_jump_land.mp3"], kind: Kind::Sound },
    Target { id: "s_fall", name: "Падение", hint: "", files: &["content\\sounds\\action_falling.ogg"], kind: Kind::Sound },
    Target { id: "s_steps", name: "Шаги", hint: "", files: &["content\\sounds\\action_footsteps_plastic.mp3"], kind: Kind::Sound },
    Target { id: "s_boom", name: "Взрыв", hint: "", files: &["content\\sounds\\impact_explosion_03.mp3"], kind: Kind::Sound },
    Target { id: "s_water", name: "Вода", hint: "", files: &["content\\sounds\\impact_water.mp3"], kind: Kind::Sound },
    Target { id: "s_swim", name: "Плавание", hint: "", files: &["content\\sounds\\action_swim.mp3"], kind: Kind::Sound },
];

/// Готовые узоры пластика (id, название). Roblox берёт у текстуры пластика только светлоту
/// (рисунок «зерна») и умножает на цвет детали — поэтому цветные узоры он не показывает,
/// а светлее / темнее / гладко — показывает.
pub const PRESETS: [(&str, &str); 6] = [
    ("smooth", "Гладкая"),
    ("light", "Светлее"),
    ("darker", "Темнее"),
    ("dark", "Тёмная"),
    ("black", "Чёрная"),
    ("grain", "Зерно"),
];

/// Узоры прошлых версий (в настройках могли остаться) — по-прежнему рисуются.
const LEGACY_PRESETS: [(&str, &str); 5] =
    [("gold", "Золото"), ("carbon", "Карбон"), ("camo", "Камуфляж"), ("neon", "Неон"), ("clean", "Гладкая")];

/// Солнце (рисуется светом: чёрное — прозрачное).
pub const SUN_PRESETS: [(&str, &str); 6] = [
    ("sun_big", "Большое"),
    ("sun_red", "Красное"),
    ("sun_blue", "Голубое"),
    ("sun_heart", "Сердце"),
    ("sun_star", "Звезда"),
    ("sun_none", "Без солнца"),
];

/// Луна.
pub const MOON_PRESETS: [(&str, &str); 6] = [
    ("moon_full", "Полная"),
    ("moon_red", "Кровавая"),
    ("moon_blue", "Голубая"),
    ("moon_heart", "Сердце"),
    ("moon_smile", "Смайл"),
    ("moon_none", "Без луны"),
];

/// Цвет солнца / луны (поверх формы узора): (RRGGBB, название). Цвета чистые — Roblox рисует
/// солнце очень ярко, и бледный цвет (розовый 1.0/0.35/0.6) у него выгорал почти в белый.
pub const BODY_COLORS: [(&str, &str); 8] = [
    ("ffffff", "Белый"),
    ("ffc81e", "Жёлтый"),
    ("ff6a00", "Оранжевый"),
    ("ff1010", "Красный"),
    ("ff1e8c", "Розовый"),
    ("a020ff", "Фиолетовый"),
    ("1e9bff", "Голубой"),
    ("1edc50", "Зелёный"),
];

/// Узор без цвета: «sun_heart#ff1e8c» → «sun_heart».
pub fn base_of(src: &str) -> &str {
    match src.split_once('#') {
        Some((b, h)) if h.len() == 6 && h.bytes().all(|c| c.is_ascii_hexdigit()) => b,
        _ => src,
    }
}

/// Цвет из «узор#RRGGBB».
fn color_of(src: &str) -> Option<(f32, f32, f32)> {
    let h = src.split_once('#')?.1;
    if h.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    Some((((v >> 16) & 255) as f32 / 255.0, ((v >> 8) & 255) as f32 / 255.0, (v & 255) as f32 / 255.0))
}

/// Цвет узора («» — свой цвет узора).
pub fn color_hex(src: &str) -> &str {
    if base_of(src) != src {
        src.split_once('#').map(|(_, h)| h).unwrap_or("")
    } else {
        ""
    }
}

/// Узор солнца/луны в нужном цвете («Без солнца» — без цвета).
pub fn with_color(preset: &str, hex: &str) -> String {
    if hex.is_empty() || preset.ends_with("_none") {
        preset.to_string()
    } else {
        format!("{preset}#{hex}")
    }
}

/// Цвета неба (небо — 6 граней с одной картинкой, поэтому ровный цвет с лёгкой дымкой).
pub const SKY_PRESETS: [(&str, &str); 6] = [
    ("sky_blue", "Голубое"),
    ("sky_sunset", "Закат"),
    ("sky_pink", "Розовое"),
    ("sky_purple", "Фиолетовое"),
    ("sky_night", "Звёзды"),
    ("sky_red", "Красное"),
];

/// Узоры для цели: у неба — свои цвета.
pub fn presets_for(id: &str) -> &'static [(&'static str, &'static str); 6] {
    match id {
        "sun" => &SUN_PRESETS,
        "moon" => &MOON_PRESETS,
        _ if target(id).map(|t| t.kind == Kind::Sky).unwrap_or(false) => &SKY_PRESETS,
        _ => &PRESETS,
    }
}

fn is_preset(src: &str) -> Option<&'static str> {
    let src = base_of(src);
    PRESETS
        .iter()
        .chain(SKY_PRESETS.iter())
        .chain(SUN_PRESETS.iter())
        .chain(MOON_PRESETS.iter())
        .chain(LEGACY_PRESETS.iter())
        .find(|(id, _)| *id == src)
        .map(|(_, n)| *n)
}

/// Версии Roblox, куда записать не получилось (файл есть, но он не наш) — для подсказки.
pub fn failed_roots(id: &str) -> Vec<PathBuf> {
    let Some(t) = target(id) else { return Vec::new() };
    roots()
        .into_iter()
        .filter(|r| {
            t.files.iter().any(|f| {
                let p = r.join(f);
                p.is_file() && !is_ours(&p, f) && !new_of(&p).exists()
            })
        })
        .collect()
}

/// В этой папке Roblox уже стоит хоть что-то наше.
pub fn has_ours(r: &Path) -> bool {
    TARGETS.iter().any(|t| {
        t.files.iter().any(|f| {
            let p = r.join(f);
            p.is_file() && (orig_of(&p).exists() || new_of(&p).exists() || is_ours(&p, f))
        })
    })
}

/// Звук «без звука».
pub const MUTE: &str = "mute";
/// Звук смерти «Oof!» — классический, он до сих пор лежит в папке Roblox (oof.ogg).
pub const OOF: &str = "oof";

pub fn target(id: &str) -> Option<&'static Target> {
    TARGETS.iter().find(|t| t.id == id)
}

/// Старые записи v2.9.0 (tex_metal=…) тоже понимаем.
pub fn known(id: &str) -> bool {
    target(id).is_some() && !RETIRED.contains(&id)
}

/// Цели 2.9.3, которые Roblox не читает (материалы из облака): не показываем, файлы убираем.
pub const RETIRED: &[&str] = &["metal", "wood", "concrete", "brick", "rest"];

/// Убрать файлы материалов, которые положила 2.9.3 (у Roblox их не было — просто удаляем).
pub fn cleanup_retired() {
    for id in RETIRED {
        restore(id);
    }
}

fn orig_of(p: &Path) -> PathBuf {
    with_suffix(p, ORIG)
}

fn new_of(p: &Path) -> PathBuf {
    with_suffix(p, NEW)
}

fn with_suffix(p: &Path, suf: &str) -> PathBuf {
    let mut s = p.as_os_str().to_os_string();
    s.push(suf);
    PathBuf::from(s)
}

/// Образец для материала, которого на ПК нет: заголовок DDS DXT1 512×512, 10 мип-уровней.
fn mat_template() -> Vec<u8> {
    let mut h = vec![0u8; 128];
    h[0..4].copy_from_slice(b"DDS ");
    for (i, v) in [(4usize, 124u32), (12, 512), (16, 512), (28, 10)] {
        h[i..i + 4].copy_from_slice(&v.to_le_bytes());
    }
    h[84..88].copy_from_slice(b"DXT1");
    h
}

/// Папка с текстурами есть — значит, материал можно положить (даже если его файла нет).
fn can_create(t: &Target, root: &Path) -> bool {
    match t.kind {
        Kind::Mat => root.join("PlatformContent").join("pc").join("textures").is_dir(),
        Kind::Sound => root.join("content").join("sounds").is_dir(),
        _ => false,
    }
}

/// Папки всех установленных версий Roblox (у самого Roblox и у Bloxstrap/Fishstrap).
pub fn roots() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> =
        crate::game::roblox_exes(None).into_iter().filter_map(|e| Some(e.parent()?.to_path_buf())).collect();
    // откуда Roblox запущен прямо сейчас (бывает и не в обычной папке — например, C:\XboxGames)
    for e in crate::boost::roblox_exe_paths() {
        if let Some(d) = e.parent() {
            let low = d.to_string_lossy().to_lowercase();
            if d.join("PlatformContent").is_dir() && !low.contains("\\windowsapps\\") {
                v.push(d.to_path_buf());
            }
        }
    }
    v.sort();
    v.dedup();
    v
}

/// Есть ли файлы этой цели хоть в одной версии.
pub fn available(t: &Target, roots: &[PathBuf]) -> bool {
    !RETIRED.contains(&t.id)
        && roots.iter().any(|r| (t.kind == Kind::Mat && can_create(t, r)) || t.files.iter().any(|f| r.join(f).is_file()))
}

/// Подпись в заголовке DDS (поле «reserved»), чтобы узнавать свои файлы.
const SIG: &[u8; 4] = b"ACL2";
/// Подпись файлов 2.9.0–2.9.1 (картинка растягивалась на весь столбик) — такие ставим заново.
const OLD_SIG: &[u8; 4] = b"ACLK";

fn has_old_sig(p: &Path) -> bool {
    use std::io::Read;
    let mut b = [0u8; 36];
    std::fs::File::open(p).and_then(|mut f| f.read_exact(&mut b)).is_ok() && &b[0..4] == b"DDS " && &b[32..36] == OLD_SIG
}

/// Это наш файл (а не родной Roblox)? Наш DDS — по подписи; любой — если совпадает с копией
/// в папке модов лаунчера (лаунчер сам кладёт её в новую версию Roblox).
fn is_ours(p: &Path, rel: &str) -> bool {
    let Ok(b) = std::fs::read(p) else { return false };
    if b.len() >= 36 && &b[0..4] == b"DDS " && (&b[32..36] == SIG || &b[32..36] == OLD_SIG) {
        return true;
    }
    crate::game::mod_dirs().iter().any(|md| {
        let q = md.join(rel);
        q.is_file() && std::fs::read(&q).map(|m| m == b).unwrap_or(false)
    })
}

/// Наша замена пропала (Roblox обновился и поставил новую версию) — надо поставить снова.
pub fn missing(id: &str) -> bool {
    let Some(t) = target(id) else { return false };
    roots().iter().any(|r| {
        t.files.iter().any(|f| {
            let p = r.join(f);
            if !p.is_file() {
                return can_create(t, r);
            }
            (!orig_of(&p).exists() && !new_of(&p).exists() && !is_ours(&p, f)) || has_old_sig(&p)
        })
    })
}

/// Записать новые байты вместо файла: сохранить оригинал (один раз) и положить копию в папку
/// модов лаунчера. `make` получает байты оригинала (образец размера) и отдаёт новые.
fn replace_all(t: &Target, make: &dyn Fn(&[u8], &str) -> Result<Vec<u8>, String>) -> Result<usize, String> {
    let roots = roots();
    if roots.is_empty() {
        return Err("Roblox не найден на этом ПК — установи его с roblox.com и запусти хоть раз".into());
    }
    let mut n = 0;
    let mut last = "в этой версии Roblox такого файла нет".to_string();
    for r in &roots {
        for f in t.files {
            let p = r.join(f);
            let o = orig_of(&p);
            let created = new_of(&p);
            let orig = if !p.is_file() || created.exists() {
                // у Roblox такого файла нет — создаём свой и помечаем, что он наш
                if !can_create(t, r) {
                    continue;
                }
                let dir = p.parent().map(Path::to_path_buf).unwrap_or_default();
                if std::fs::create_dir_all(&dir).is_err() || std::fs::write(&created, b"AutoClicker").is_err() {
                    last = "Windows не дала создать файл в папке Roblox".into();
                    continue;
                }
                mat_template()
            } else {
                let sample = if o.exists() {
                    o.clone()
                } else if is_ours(&p, f) {
                    p.clone()
                } else {
                    if let Err(e) = std::fs::copy(&p, &o) {
                        last = format!("не получилось сохранить оригинал: {e}");
                        continue;
                    }
                    o.clone()
                };
                match std::fs::read(&sample) {
                    Ok(b) => b,
                    Err(e) => {
                        last = e.to_string();
                        continue;
                    }
                }
            };
            let bytes = match make(&orig, f) {
                Ok(b) => b,
                Err(e) => {
                    last = e;
                    continue;
                }
            };
            match std::fs::write(&p, &bytes) {
                Ok(()) => {
                    n += 1;
                    for md in crate::game::mod_dirs() {
                        let q = md.join(f);
                        if let Some(dir) = q.parent() {
                            if std::fs::create_dir_all(dir).is_ok() && std::fs::write(&q, &bytes).is_ok() {
                                let mut m = q.as_os_str().to_os_string();
                                m.push(MARK);
                                let _ = std::fs::write(PathBuf::from(m), b"AutoClicker");
                            }
                        }
                    }
                }
                Err(e) => last = format!("Windows не дала записать файл ({e}). Закрой Roblox и попробуй снова"),
            }
        }
    }
    if n == 0 {
        Err(last)
    } else {
        Ok(n)
    }
}

/// Поставить картинку (текстура или небо). Возвращает, сколько файлов заменено.
pub fn apply_image(id: &str, img: &Img) -> Result<usize, String> {
    let t = target(id).ok_or("неизвестная цель")?;
    replace_all(t, &|orig: &[u8], _| {
        if t.kind == Kind::Pic {
            // солнце/луна: настоящий JPEG того же размера, что у Roblox
            let (w, h) = jpeg_dims(orig).unwrap_or((256, 256));
            jpeg_full(&cover(img, w, h)).ok_or_else(|| "не получилось собрать JPEG".to_string())
        } else if orig.len() >= 128 && &orig[0..4] == b"DDS " {
            match build_dds(orig, img) {
                Ok(b) => Ok(b),
                // небо в формате, который мы не пересобираем, — PNG (так делают и лаунчеры)
                Err(e) if t.kind == Kind::Sky => png_full(&cover(img, 512, 512)).ok_or(e),
                Err(e) => Err(e),
            }
        } else if t.kind == Kind::Sky {
            png_full(&cover(img, 512, 512)).ok_or_else(|| "не получилось собрать PNG".to_string())
        } else {
            Err("родной файл не DDS — такой не трогаю".into())
        }
    })
}

/// Поставить звук: `src` — MUTE или путь к файлу mp3/ogg/wav.
pub fn apply_sound(id: &str, src: &str) -> Result<usize, String> {
    let t = target(id).ok_or("неизвестный звук")?;
    if src == MUTE {
        // тишина в том же формате, что у файла Roblox (OGG — в .ogg, MP3 — в .mp3)
        return replace_all(t, &|_, rel| Ok(silent_for(rel)));
    }
    let bytes = if src == OOF {
        classic_oof().ok_or("в этой версии Roblox нет классического звука oof.ogg")?
    } else {
        let b = std::fs::read(src).map_err(|e| format!("файл не открылся: {e}"))?;
        if b.len() > 8 << 20 {
            return Err("файл больше 8 МБ — возьми звук покороче".into());
        }
        let ok = b.starts_with(b"OggS") || b.starts_with(b"RIFF") || b.starts_with(b"ID3") || (b.len() > 2 && b[0] == 0xFF && b[1] & 0xE0 == 0xE0);
        if !ok {
            return Err("это не звук MP3/OGG/WAV".into());
        }
        b
    };
    replace_all(t, &|_, _| Ok(bytes.clone()))
}

/// Классический «Oof!» из папки Roblox (родной oof.ogg — из копии, если файл уже наш).
fn classic_oof() -> Option<Vec<u8>> {
    const REL: &str = "content\\sounds\\oof.ogg";
    for r in roots() {
        let p = r.join(REL);
        let o = orig_of(&p);
        if let Ok(b) = std::fs::read(&o) {
            if b.starts_with(b"OggS") {
                return Some(b);
            }
        }
        if p.is_file() && !new_of(&p).exists() && !is_ours(&p, REL) {
            if let Ok(b) = std::fs::read(&p) {
                if b.starts_with(b"OggS") && b.len() > 2000 {
                    return Some(b);
                }
            }
        }
    }
    None
}

/// Тишина в формате файла Roblox.
fn silent_for(rel: &str) -> Vec<u8> {
    let low = rel.to_ascii_lowercase();
    if low.ends_with(".ogg") {
        include_bytes!("../assets/sounds/silent.ogg").to_vec()
    } else if low.ends_with(".mp3") {
        include_bytes!("../assets/sounds/silent.mp3").to_vec()
    } else {
        silent_wav()
    }
}

/// Размер JPEG (у родного солнца/луны) — свой файл кладём того же размера.
fn jpeg_dims(b: &[u8]) -> Option<(i32, i32)> {
    let mut d = jpeg_decoder::Decoder::new(b);
    d.read_info().ok()?;
    let i = d.info()?;
    Some(((i.width as i32).clamp(64, 1024), (i.height as i32).clamp(64, 1024)))
}

/// Картинка → JPEG (качество 95).
fn jpeg_full(img: &Img) -> Option<Vec<u8>> {
    let mut rgb = Vec::with_capacity(img.px.len() * 3);
    for p in &img.px {
        rgb.extend_from_slice(&[(p & 0xFF) as u8, ((p >> 8) & 0xFF) as u8, ((p >> 16) & 0xFF) as u8]);
    }
    let mut out: Vec<u8> = Vec::new();
    let enc = jpeg_encoder::Encoder::new(&mut out, 95);
    enc.encode(&rgb, img.w as u16, img.h as u16, jpeg_encoder::ColorType::Rgb).ok()?;
    Some(out)
}

/// Поставить то, что записано в настройках (узор/картинка или звук).
pub fn apply_src(id: &str, src: &str) -> Result<usize, String> {
    let t = target(id).ok_or("неизвестная цель")?;
    if t.kind == Kind::Sound {
        return apply_sound(id, src);
    }
    let img = final_image(t, src).ok_or("картинка не открылась — нужен PNG или JPG")?;
    apply_image(id, &img)
}

/// Картинка, которая пойдёт в файл Roblox (для текстур — с подогнанной яркостью).
fn final_image(t: &Target, src: &str) -> Option<Img> {
    if t.kind == Kind::Pic && is_preset(src).is_none() {
        // своё фото для солнца/луны: прозрачное — чёрным (Roblox рисует их светом, чёрное не видно)
        let mut img = crate::xhair::load_image(src)?;
        for p in img.px.iter_mut() {
            let a = *p >> 24;
            let mix = |c: u32| c * a / 255;
            *p = 0xFF00_0000 | mix((*p >> 16) & 0xFF) << 16 | mix((*p >> 8) & 0xFF) << 8 | mix(*p & 0xFF);
        }
        return Some(img);
    }
    if t.kind == Kind::Pic {
        return Some(preset_n(src, 512));
    }
    let mut img = source_image(src)?;
    if t.kind == Kind::Dds || t.kind == Kind::Mat {
        // Родная текстура пластика — серая около 48 % яркости: Roblox умножает её на цвет детали (×2).
        // Подгоняем к нужной средней яркости: 48 % — цвет детали как был, меньше — темнее, больше — светлее.
        let target = match src {
            "light" => 0.66,
            "darker" => 0.30,
            "dark" => 0.17,
            "black" => 0.05,
            _ => 0.48,
        };
        calibrate(&mut img, target);
    }
    Some(img)
}

/// Подогнать среднюю яркость картинки к `target` (0..1), сохранив цвет и рисунок.
pub fn calibrate(img: &mut Img, target: f32) {
    if img.px.is_empty() {
        return;
    }
    let mut sum = 0.0f64;
    for p in &img.px {
        let (r, g, b) = ((p & 0xFF) as f64, ((p >> 8) & 0xFF) as f64, ((p >> 16) & 0xFF) as f64);
        sum += (0.299 * r + 0.587 * g + 0.114 * b) / 255.0;
    }
    let avg = (sum / img.px.len() as f64).max(0.01) as f32;
    let k = (target / avg).clamp(0.05, 6.0);
    for p in img.px.iter_mut() {
        let c = |v: u32| ((v as f32 * k).round().clamp(0.0, 255.0)) as u32;
        *p = 0xFF00_0000 | c((*p >> 16) & 0xFF) << 16 | c((*p >> 8) & 0xFF) << 8 | c(*p & 0xFF);
    }
}

/// Картинка → PNG на весь кадр (без прозрачных полей).
fn png_full(img: &Img) -> Option<Vec<u8>> {
    let mut rgba = Vec::with_capacity(img.px.len() * 4);
    for p in &img.px {
        rgba.extend_from_slice(&[(p & 0xFF) as u8, ((p >> 8) & 0xFF) as u8, ((p >> 16) & 0xFF) as u8, 255]);
    }
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, img.w as u32, img.h as u32);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut w = enc.write_header().ok()?;
        w.write_image_data(&rgba).ok()?;
    }
    Some(out)
}

/// DDS-файл → PNG (верхний уровень), для проверки в CI.
pub fn dds_png(path: &str) -> Option<Vec<u8>> {
    let img = decode_dds(&std::fs::read(path).ok()?)?;
    png_full(&img)
}

/// Тишина: WAV 0,2 с (Roblox узнаёт формат по содержимому файла).
fn silent_wav() -> Vec<u8> {
    let n: u32 = 4410;
    let mut v = Vec::with_capacity(44 + n as usize);
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&(36 + n).to_le_bytes());
    v.extend_from_slice(b"WAVEfmt ");
    v.extend_from_slice(&16u32.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes()); // PCM
    v.extend_from_slice(&1u16.to_le_bytes()); // моно
    v.extend_from_slice(&22050u32.to_le_bytes());
    v.extend_from_slice(&22050u32.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&8u16.to_le_bytes());
    v.extend_from_slice(b"data");
    v.extend_from_slice(&n.to_le_bytes());
    v.resize(44 + n as usize, 0x80);
    v
}

/// Вернуть родное.
pub fn restore(id: &str) {
    let Some(t) = target(id) else { return };
    for r in roots() {
        for f in t.files {
            let p = r.join(f);
            let o = orig_of(&p);
            if o.exists() && std::fs::copy(&o, &p).is_ok() {
                let _ = std::fs::remove_file(&o);
            }
            let n = new_of(&p);
            if n.exists() {
                // файла у Roblox не было — убираем наш (и пустую папку материала)
                if !p.exists() || std::fs::remove_file(&p).is_ok() {
                    let _ = std::fs::remove_file(&n);
                    if let Some(d) = p.parent() {
                        let _ = std::fs::remove_dir(d);
                    }
                }
            }
        }
    }
    for md in crate::game::mod_dirs() {
        for f in t.files {
            let q = md.join(f);
            let mut m = q.as_os_str().to_os_string();
            m.push(MARK);
            let m = PathBuf::from(m);
            if m.exists() {
                let _ = std::fs::remove_file(&q);
                let _ = std::fs::remove_file(&m);
            }
        }
    }
}

/// Что выбрано в программе (из settings.ini): id → источник.
fn chosen() -> Vec<(String, String)> {
    let Some(p) = std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("AutoClicker").join("settings.ini")) else {
        return Vec::new();
    };
    std::fs::read_to_string(p)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let (k, v) = l.split_once('=')?;
            Some((k.trim().strip_prefix("tex_")?.to_string(), v.trim().to_string()))
        })
        .collect()
}

fn fnv(b: &[u8]) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for &x in b {
        h = (h ^ x as u32).wrapping_mul(0x0100_0193);
    }
    h
}

fn ago(t: std::time::SystemTime) -> String {
    match std::time::SystemTime::now().duration_since(t) {
        Ok(d) if d.as_secs() < 120 => format!("{} с назад", d.as_secs()),
        Ok(d) if d.as_secs() < 7200 => format!("{} мин назад", d.as_secs() / 60),
        Ok(d) if d.as_secs() < 172_800 => format!("{} ч назад", d.as_secs() / 3600),
        Ok(d) => format!("{} дн назад", d.as_secs() / 86400),
        Err(_) => "только что".into(),
    }
}

/// Записано ли в файл именно то, что сейчас выбрано (а не старый узор).
fn matches_choice(t: &Target, p: &Path, src: &str, cur: &[u8]) -> Option<bool> {
    if t.kind == Kind::Sound {
        let want = if src == MUTE { silent_wav() } else { std::fs::read(src).ok()? };
        return Some(want == cur);
    }
    let o = orig_of(p);
    let orig = std::fs::read(&o).ok()?;
    if orig.len() < 128 || &orig[0..4] != b"DDS " {
        return None;
    }
    let img = final_image(t, src)?;
    Some(build_dds(&orig, &img).ok()? == cur)
}

/// Для отчёта: что лежит в каждой версии Roblox (родное / наше / то ли, что выбрано, и видит ли
/// это уже запущенный Roblox).
pub fn diag() -> String {
    use std::fmt::Write;
    let mut o = String::new();
    let roots = roots();
    let chosen = chosen();
    let started = crate::boost::roblox_started();
    match started {
        Some(t) => {
            let _ = writeln!(o, "  Roblox запущен: {}\r", ago(t));
        }
        None => {
            let _ = writeln!(o, "  Roblox сейчас не запущен\r");
        }
    }
    let _ = writeln!(
        o,
        "  выбрано в программе: {}\r",
        if chosen.is_empty() {
            "ничего".to_string()
        } else {
            chosen.iter().map(|(k, v)| format!("{k}={}", if v == MUTE { "без звука".to_string() } else { source_name(v) })).collect::<Vec<_>>().join(", ")
        }
    );
    if roots.is_empty() {
        let _ = writeln!(o, "  версий Roblox не найдено\r");
    }
    let mut stale = false;
    for r in &roots {
        let _ = writeln!(o, "  {}\r", r.display());
        if let Ok(j) = std::fs::read_to_string(r.join("ClientSettings").join("ClientAppSettings.json")) {
            let pick: Vec<String> = ["DFIntDebugFRMQualityLevelOverride", "DFIntTextureQualityOverride"]
                .iter()
                .filter_map(|k| {
                    let i = j.find(k)? + k.len();
                    let v: String = j[i..].chars().skip_while(|c| !c.is_ascii_digit()).take_while(|c| c.is_ascii_digit()).collect();
                    Some(format!("{k}={v}"))
                })
                .collect();
            let _ = writeln!(o, "    флаги графики: {}\r", if pick.is_empty() { "нет".to_string() } else { pick.join(", ") });
        }
        for t in TARGETS {
            if RETIRED.contains(&t.id) {
                continue;
            }
            let src = chosen.iter().find(|(k, _)| k == t.id).map(|(_, v)| v.as_str());
            let n = if t.kind == Kind::Sound { t.files.len() } else { 1 };
            for f in t.files.iter().take(n) {
                let p = r.join(f);
                let fname = Path::new(f).file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
                if !p.is_file() {
                    if t.kind == Kind::Sound {
                        let _ = writeln!(o, "    {} ({fname}): файла нет у Roblox{}\r", t.name, if src.is_some() { " — не создан!" } else { "" });
                    }
                    continue;
                }
                let b = std::fs::read(&p).unwrap_or_default();
                let head = if b.len() >= 128 && &b[0..4] == b"DDS " {
                    format!("DDS {}×{} {}", u32_at(&b, 16), u32_at(&b, 12), String::from_utf8_lossy(&b[84..88]))
                } else {
                    String::from_utf8_lossy(&b[..b.len().min(4)]).to_string()
                };
                let o_path = orig_of(&p);
                let differs = o_path.exists() && std::fs::read(&o_path).map(|ob| ob != b).unwrap_or(false);
                let ours = new_of(&p).exists() || is_ours(&p, f) || differs;
                let mtime = std::fs::metadata(&p).and_then(|m| m.modified()).ok();
                let verdict = match (ours, src) {
                    (true, Some(s)) => match matches_choice(t, &p, s, &b) {
                        Some(true) => "= выбранное ✓".to_string(),
                        Some(false) => "НЕ то, что выбрано (лежит старое)!".to_string(),
                        None => String::new(),
                    },
                    (false, Some(_)) => "выбрано, но файл родной!".to_string(),
                    _ => String::new(),
                };
                let late = match (started, mtime) {
                    (Some(st), Some(mt)) if ours && mt > st => {
                        stale = true;
                        ", записан ПОСЛЕ запуска Roblox — он его ещё не видит"
                    }
                    _ => "",
                };
                let _ = writeln!(
                    o,
                    "    {} ({fname}): {} КБ, {head}, #{:08x}, {}, оригинал сохранён: {}, записан {}{late} {verdict}\r",
                    t.name,
                    b.len() / 1024,
                    fnv(&b),
                    if new_of(&p).exists() { "НАШ (у Roblox его не было)" } else if ours { "НАШ" } else { "родной Roblox" },
                    o_path.exists(),
                    mtime.map(ago).unwrap_or_default(),
                );
            }
        }
    }
    if stale {
        let _ = writeln!(o, "  ⚠ Roblox открыт со старыми файлами: закрой его полностью (и в трее) и открой снова.\r");
    }
    o
}

/// Есть файлы, которые записаны после запуска открытого Roblox (он их ещё не видит).
pub fn stale_in_running() -> bool {
    let Some(st) = crate::boost::roblox_started() else { return false };
    roots().iter().any(|r| {
        TARGETS.iter().filter(|t| !RETIRED.contains(&t.id)).any(|t| {
            t.files.iter().any(|f| {
                let p = r.join(f);
                (orig_of(&p).exists() || new_of(&p).exists())
                    && std::fs::metadata(&p).and_then(|m| m.modified()).map(|m| m > st).unwrap_or(false)
            })
        })
    })
}

pub fn restore_all() {
    for t in TARGETS {
        restore(t.id);
    }
}

/// Как выглядит родная текстура (для предпросмотра): верхний уровень DDS → картинка до 128 px.
pub fn original_preview(id: &str, roots: &[PathBuf]) -> Option<Img> {
    let t = target(id)?;
    for r in roots {
        for f in t.files {
            let p = r.join(f);
            let o = orig_of(&p);
            let src = if o.exists() { o } else { p };
            if let Ok(b) = std::fs::read(&src) {
                if let Some(img) = decode_dds(&b).or_else(|| crate::rbxinfo::decode_image(&b)) {
                    return Some(if img.w > 128 || img.h > 128 { img.fit(128, 128) } else { img });
                }
            }
        }
    }
    None
}

fn c565(c: u16) -> [u32; 3] {
    let r = ((c >> 11) & 31) as u32;
    let g = ((c >> 5) & 63) as u32;
    let b = (c & 31) as u32;
    [(r << 3) | (r >> 2), (g << 2) | (g >> 4), (b << 3) | (b >> 2)]
}

/// Распаковать верхний уровень DDS (DXT1/DXT3/DXT5 и то же в DX10). Альфу не берём.
fn decode_dds(b: &[u8]) -> Option<Img> {
    if b.len() < 128 || &b[0..4] != b"DDS " {
        return None;
    }
    let h = u32_at(b, 12) as i32;
    let w = u32_at(b, 16) as i32;
    if w <= 0 || h <= 0 || w > 4096 || h > 4096 {
        return None;
    }
    let four = [b[84], b[85], b[86], b[87]];
    let (mut off, block, coff) = match &four {
        b"DXT1" => (128usize, 8usize, 0usize),
        b"DXT3" | b"DXT5" => (128, 16, 8),
        b"DX10" if b.len() >= 148 => match u32_at(b, 128) {
            70..=72 => (148, 8, 0),
            73..=78 => (148, 16, 8),
            _ => return None,
        },
        _ => return None,
    };
    let (bw, bh) = ((w + 3) / 4, (h + 3) / 4);
    if b.len() < off + (bw * bh) as usize * block {
        return None;
    }
    let mut px = vec![0u32; (w * h) as usize];
    for by in 0..bh {
        for bx in 0..bw {
            let k = off + coff;
            let c0 = u16::from_le_bytes([b[k], b[k + 1]]);
            let c1 = u16::from_le_bytes([b[k + 2], b[k + 3]]);
            let idx = u32_at(b, k + 4);
            let (a, z) = (c565(c0), c565(c1));
            let pal = if c0 > c1 || block == 16 {
                [a, z, [(2 * a[0] + z[0]) / 3, (2 * a[1] + z[1]) / 3, (2 * a[2] + z[2]) / 3], [(a[0] + 2 * z[0]) / 3, (a[1] + 2 * z[1]) / 3, (a[2] + 2 * z[2]) / 3]]
            } else {
                [a, z, [(a[0] + z[0]) / 2, (a[1] + z[1]) / 2, (a[2] + z[2]) / 2], [0, 0, 0]]
            };
            for y in 0..4 {
                for x in 0..4 {
                    let (sx, sy) = (bx * 4 + x, by * 4 + y);
                    if sx < w && sy < h {
                        let c = pal[((idx >> ((y * 4 + x) * 2)) & 3) as usize];
                        px[(sy * w + sx) as usize] = 0xFF00_0000 | c[2] << 16 | c[1] << 8 | c[0];
                    }
                }
            }
            off += block;
        }
    }
    Some(Img { w, h, px })
}

// ---------------- DDS ----------------

struct Dds {
    w: u32,
    h: u32,
    mips: u32,
    /// true — DXT1 (BC1), false — DXT5 (BC3)
    bc1: bool,
}

fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

/// Прочитать из оригинального DDS размер, мип-уровни и формат.
fn read_dds(b: &[u8]) -> Result<Dds, String> {
    if b.len() < 128 || &b[0..4] != b"DDS " {
        return Err("это не DDS-файл".into());
    }
    let h = u32_at(b, 12);
    let w = u32_at(b, 16);
    let mips = u32_at(b, 28).max(1);
    let four: [u8; 4] = [b[84], b[85], b[86], b[87]];
    let bc1 = match &four {
        b"DXT1" => true,
        b"DX10" if b.len() >= 148 => matches!(u32_at(b, 128), 70 | 71 | 72),
        _ => false,
    };
    if w == 0 || h == 0 || w > 4096 || h > 4096 {
        return Err("странный размер текстуры".into());
    }
    Ok(Dds { w, h, mips: mips.min(13), bc1 })
}

fn rgb565(r: u32, g: u32, b: u32) -> u16 {
    (((r * 31 + 127) / 255) << 11 | ((g * 63 + 127) / 255) << 5 | ((b * 31 + 127) / 255)) as u16
}

fn unpack565(c: u16) -> [i32; 3] {
    let r = ((c >> 11) & 31) as i32;
    let g = ((c >> 5) & 63) as i32;
    let b = (c & 31) as i32;
    [(r << 3) | (r >> 2), (g << 2) | (g >> 4), (b << 3) | (b >> 2)]
}

/// Сжать блок 4×4 (RGB) в BC1: 8 байт. Всегда 4-цветный режим.
fn bc1_block(px: &[[u8; 4]; 16], out: &mut Vec<u8>) {
    let (mut lo, mut hi) = ([255u32; 3], [0u32; 3]);
    for p in px {
        for c in 0..3 {
            lo[c] = lo[c].min(p[c] as u32);
            hi[c] = hi[c].max(p[c] as u32);
        }
    }
    // чуть сжать диапазон внутрь — меньше «ступенек»
    for c in 0..3 {
        let inset = (hi[c] - lo[c]) / 16;
        lo[c] += inset;
        hi[c] -= inset;
    }
    let mut c0 = rgb565(hi[0], hi[1], hi[2]);
    let mut c1 = rgb565(lo[0], lo[1], lo[2]);
    if c0 < c1 {
        std::mem::swap(&mut c0, &mut c1);
    }
    let mut idx = 0u32;
    if c0 != c1 {
        let a = unpack565(c0);
        let b = unpack565(c1);
        let pal = [
            a,
            b,
            [(2 * a[0] + b[0]) / 3, (2 * a[1] + b[1]) / 3, (2 * a[2] + b[2]) / 3],
            [(a[0] + 2 * b[0]) / 3, (a[1] + 2 * b[1]) / 3, (a[2] + 2 * b[2]) / 3],
        ];
        for (i, p) in px.iter().enumerate() {
            let mut best = 0;
            let mut bd = i32::MAX;
            for (k, q) in pal.iter().enumerate() {
                let d = (p[0] as i32 - q[0]).pow(2) + (p[1] as i32 - q[1]).pow(2) + (p[2] as i32 - q[2]).pow(2);
                if d < bd {
                    bd = d;
                    best = k as u32;
                }
            }
            idx |= best << (i * 2);
        }
    }
    out.extend_from_slice(&c0.to_le_bytes());
    out.extend_from_slice(&c1.to_le_bytes());
    out.extend_from_slice(&idx.to_le_bytes());
}

/// Один мип-уровень → блоки BC1/BC3.
fn compress(img: &Img, bc1: bool, out: &mut Vec<u8>) {
    let (w, h) = (img.w.max(1), img.h.max(1));
    let bw = (w + 3) / 4;
    let bh = (h + 3) / 4;
    for by in 0..bh {
        for bx in 0..bw {
            let mut px = [[0u8; 4]; 16];
            for y in 0..4 {
                for x in 0..4 {
                    let sx = (bx * 4 + x).min(w - 1);
                    let sy = (by * 4 + y).min(h - 1);
                    let p = img.px[(sy * w + sx) as usize];
                    px[(y * 4 + x) as usize] = [(p & 0xFF) as u8, ((p >> 8) & 0xFF) as u8, ((p >> 16) & 0xFF) as u8, 255];
                }
            }
            if !bc1 {
                // альфа-блок BC3: везде 255
                out.extend_from_slice(&[255, 255, 0, 0, 0, 0, 0, 0]);
            }
            bc1_block(&px, out);
        }
    }
}

/// Картинка нужного размера: обрезать по центру до пропорций и растянуть.
fn cover(src: &Img, w: i32, h: i32) -> Img {
    if src.w <= 0 || src.h <= 0 {
        return Img { w, h, px: vec![0xFF80_8080; (w * h) as usize] };
    }
    let k = (w as f32 / src.w as f32).max(h as f32 / src.h as f32);
    let (cw, ch) = ((w as f32 / k).round() as i32, (h as f32 / k).round() as i32);
    let (ox, oy) = ((src.w - cw).max(0) / 2, (src.h - ch).max(0) / 2);
    let mut crop = Img { w: cw.max(1), h: ch.max(1), px: vec![0; (cw.max(1) * ch.max(1)) as usize] };
    for y in 0..crop.h {
        for x in 0..crop.w {
            let sx = (x + ox).min(src.w - 1);
            let sy = (y + oy).min(src.h - 1);
            crop.px[(y * crop.w + x) as usize] = src.px[(sy * src.w + sx) as usize] | 0xFF00_0000;
        }
    }
    let f = crop.fit(w, h);
    if f.w == w && f.h == h {
        return f;
    }
    // fit мог дать на пиксель меньше — дорисуем краем
    let mut o = Img { w, h, px: vec![0; (w * h) as usize] };
    for y in 0..h {
        for x in 0..w {
            o.px[(y * w + x) as usize] = f.px[((y.min(f.h - 1)) * f.w + x.min(f.w - 1)) as usize];
        }
    }
    o
}

/// Для предпросмотра: картинка ровно w×h (обрезка по центру).
pub fn cover_pub(src: &Img, w: i32, h: i32) -> Img {
    cover(src, w.max(1), h.max(1))
}

/// Собрать новый DDS по образцу оригинала.
fn build_dds(orig: &[u8], img: &Img) -> Result<Vec<u8>, String> {
    let d = read_dds(orig)?;
    let mut out = Vec::with_capacity(orig.len());
    // свой стандартный заголовок (DXT1 или DXT5), размеры и мипы — как у оригинала
    let mut hdr = [0u8; 128];
    hdr[0..4].copy_from_slice(b"DDS ");
    hdr[32..36].copy_from_slice(SIG);
    let put = |h: &mut [u8; 128], i: usize, v: u32| h[i..i + 4].copy_from_slice(&v.to_le_bytes());
    put(&mut hdr, 4, 124);
    put(&mut hdr, 8, 0x1 | 0x2 | 0x4 | 0x1000 | 0x80000 | if d.mips > 1 { 0x20000 } else { 0 });
    put(&mut hdr, 12, d.h);
    put(&mut hdr, 16, d.w);
    let block = if d.bc1 { 8 } else { 16 };
    put(&mut hdr, 20, ((d.w + 3) / 4) * ((d.h + 3) / 4) * block);
    put(&mut hdr, 28, d.mips);
    put(&mut hdr, 76, 32);
    put(&mut hdr, 80, 0x4); // DDPF_FOURCC
    hdr[84..88].copy_from_slice(if d.bc1 { b"DXT1" } else { b"DXT5" });
    put(&mut hdr, 108, 0x1000 | if d.mips > 1 { 0x400008 } else { 0 });
    out.extend_from_slice(&hdr);
    // У нового Roblox текстура пластика — столбик из 16 квадратов 128×128 (для «плитки Ванга»).
    // Растягивать картинку на весь столбик нельзя — кладём её целиком в каждый квадрат.
    let (w, h) = (d.w as i32, d.h as i32);
    let base = if h > w && h % w == 0 {
        let sq = cover(img, w, w);
        Img { w, h, px: (0..h / w).flat_map(|_| sq.px.iter().copied()).collect() }
    } else if w > h && w % h == 0 {
        let sq = cover(img, h, h);
        let mut px = Vec::with_capacity((w * h) as usize);
        for y in 0..h {
            for _ in 0..w / h {
                px.extend_from_slice(&sq.px[(y * h) as usize..((y + 1) * h) as usize]);
            }
        }
        Img { w, h, px }
    } else {
        cover(img, w, h)
    };
    for m in 0..d.mips {
        let (mw, mh) = ((d.w >> m).max(1) as i32, (d.h >> m).max(1) as i32);
        let lvl = if m == 0 { base.clone() } else { cover(&base, mw, mh) };
        compress(&lvl, d.bc1, &mut out);
    }
    Ok(out)
}

// ---------------- готовые узоры ----------------

fn hash(x: i32, y: i32, s: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(374_761_393) ^ (y as u32).wrapping_mul(668_265_263) ^ s.wrapping_mul(2_246_822_519);
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    ((h ^ (h >> 16)) & 0xFFFF) as f32 / 65535.0
}

/// Плавный шум (бесшовный с периодом `p` клеток).
fn noise(x: f32, y: f32, p: i32, s: u32) -> f32 {
    let (xi, yi) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - xi as f32, y - yi as f32);
    let sm = |t: f32| t * t * (3.0 - 2.0 * t);
    let g = |a: i32, b: i32| hash(a.rem_euclid(p), b.rem_euclid(p), s);
    let a = g(xi, yi) + (g(xi + 1, yi) - g(xi, yi)) * sm(fx);
    let b = g(xi, yi + 1) + (g(xi + 1, yi + 1) - g(xi, yi + 1)) * sm(fx);
    a + (b - a) * sm(fy)
}

fn rgb(r: f32, g: f32, b: f32) -> u32 {
    let c = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    0xFF00_0000 | c(b) << 16 | c(g) << 8 | c(r)
}

/// Готовый узор 256×256 (бесшовный — текстуры материалов повторяются плиткой).
pub fn preset(id: &str) -> Img {
    preset_n(id, 256)
}

/// Готовый узор n×n (у солнца и луны «узор#RRGGBB» — форма в своём цвете).
pub fn preset_n(id: &str, n: i32) -> Img {
    let col = color_of(id);
    let id = base_of(id);
    let mut px = vec![0u32; (n * n) as usize];
    for y in 0..n {
        for x in 0..n {
            let (fx, fy) = (x as f32 / n as f32, y as f32 / n as f32);
            let c = match id {
                "gold" => {
                    // шлифованное золото: продольные штрихи + мягкий шум
                    let brush = noise(fx * 4.0, fy * 64.0, 64, 3) * 0.18;
                    let soft = noise(fx * 6.0, fy * 6.0, 6, 7) * 0.2;
                    let v = 0.72 + brush + soft;
                    rgb(1.0 * v, 0.78 * v, 0.34 * v)
                }
                "carbon" => {
                    // плетение карбона: клетки 16 px, нити по диагонали
                    let (cx, cy) = (x / 16, y / 16);
                    let horiz = (cx + cy) % 2 == 0;
                    let t = if horiz { (y % 16) as f32 / 16.0 } else { (x % 16) as f32 / 16.0 };
                    let shade = 0.10 + 0.16 * (std::f32::consts::PI * t).sin();
                    let v = shade + hash(x, y, 9) * 0.03;
                    rgb(v, v, v * 1.08)
                }
                "camo" => {
                    let a = noise(fx * 4.0, fy * 4.0, 4, 11) * 0.6 + noise(fx * 8.0, fy * 8.0, 8, 12) * 0.4;
                    let b = noise(fx * 4.0, fy * 4.0, 4, 21) * 0.6 + noise(fx * 8.0, fy * 8.0, 8, 22) * 0.4;
                    if a > 0.62 {
                        rgb(0.20, 0.17, 0.12)
                    } else if b > 0.58 {
                        rgb(0.45, 0.40, 0.26)
                    } else if a < 0.38 {
                        rgb(0.23, 0.31, 0.17)
                    } else {
                        rgb(0.36, 0.44, 0.25)
                    }
                }
                "neon" => {
                    let gx = (x % 32) as i32;
                    let gy = (y % 32) as i32;
                    let d = gx.min(32 - gx).min(gy).min(32 - gy) as f32;
                    let glow = (1.0 - d / 5.0).max(0.0);
                    rgb(0.05 + 0.15 * glow, 0.06 + 0.9 * glow, 0.10 + 0.95 * glow)
                }
                s if s.starts_with("sky_") => {
                    let haze = noise(fx * 3.0, fy * 3.0, 3, 17) * 0.08;
                    let (r, g, b) = match s {
                        "sky_blue" => (0.42, 0.68, 0.98),
                        "sky_sunset" => (1.0, 0.55, 0.25),
                        "sky_pink" => (1.0, 0.55, 0.78),
                        "sky_purple" => (0.48, 0.30, 0.85),
                        "sky_red" => (0.80, 0.12, 0.12),
                        _ => (0.03, 0.04, 0.12),
                    };
                    if s == "sky_night" && hash(x, y, 31) > 0.994 {
                        let v = 0.7 + hash(x, y, 32) * 0.3;
                        rgb(v, v, v)
                    } else {
                        rgb(r + haze, g + haze, b + haze)
                    }
                }
                "dark" => {
                    let v = 0.13 + noise(fx * 16.0, fy * 16.0, 16, 5) * 0.06;
                    rgb(v, v, v)
                }
                "smooth" => rgb(0.48, 0.48, 0.48),
                "light" | "darker" | "black" => {
                    // ровный серый с лёгким «зерном», как у родного (яркость подгонится сама)
                    let v = 0.42 + noise(fx * 16.0, fy * 16.0, 16, 5) * 0.12;
                    rgb(v, v, v)
                }
                "grain" => {
                    // крупное контрастное зерно
                    let v = 0.15 + noise(fx * 12.0, fy * 12.0, 12, 41) * 0.55 + hash(x, y, 43) * 0.18;
                    rgb(v, v, v)
                }
                s if s.starts_with("sun_") || s.starts_with("moon_") => sky_body(s, fx, fy, col),
                _ => rgb(0.82, 0.82, 0.82),
            };
            px[(y * n + x) as usize] = c;
        }
    }
    Img { w: n, h: n, px }
}

/// Солнце и луна (на чёрном — Roblox рисует их светом, чёрное прозрачное).
fn sky_body(id: &str, fx: f32, fy: f32, col: Option<(f32, f32, f32)>) -> u32 {
    let (dx, dy) = (fx - 0.5, fy - 0.5);
    let d = (dx * dx + dy * dy).sqrt();
    let ang = dy.atan2(dx);
    // мягкий край диска радиуса r и свечение вокруг
    let disc = |r: f32| ((r - d) * 90.0).clamp(0.0, 1.0);
    let glow = |r: f32, k: f32| if d > r { (-(d - r) * k).exp() } else { 1.0 };
    // сердце: (x²+y²−1)³ − x²y³ ≤ 0
    let heart = |sc: f32| {
        let (x, y) = (dx * sc, -dy * sc + 0.25);
        let v = (x * x + y * y - 1.0).powi(3) - x * x * y * y * y;
        (-v * 40.0).clamp(0.0, 1.0)
    };
    let (r, g, b, a) = match id {
        "sun_big" => {
            let c = disc(0.27).max(glow(0.27, 9.0) * 0.8);
            (1.0, 0.95, 0.78, c)
        }
        "sun_red" => (1.0, 0.28, 0.12, disc(0.2).max(glow(0.2, 10.0) * 0.7)),
        "sun_blue" => (0.45, 0.75, 1.0, disc(0.2).max(glow(0.2, 10.0) * 0.7)),
        "sun_heart" => (1.0, 0.35, 0.6, heart(3.2).max(glow(0.28, 12.0) * 0.35)),
        "sun_star" => {
            let rr = 0.12 + 0.2 * ((5.0 * ang).cos() * 0.5 + 0.5).powi(4);
            (1.0, 0.86, 0.3, ((rr - d) * 90.0).clamp(0.0, 1.0).max(glow(0.14, 12.0) * 0.4))
        }
        "moon_full" | "moon_red" | "moon_blue" => {
            let crater = noise(fx * 6.0, fy * 6.0, 6, 51) * 0.35 + noise(fx * 14.0, fy * 14.0, 14, 52) * 0.15;
            let v = disc(0.4) * (0.62 + crater);
            match id {
                "moon_red" => (0.95 * v, 0.3 * v, 0.2 * v, 1.0),
                "moon_blue" => (0.55 * v, 0.78 * v, 1.0 * v, 1.0),
                _ => (0.92 * v, 0.92 * v, 0.88 * v, 1.0),
            }
        }
        "moon_heart" => (1.0, 0.75, 0.85, heart(2.6)),
        "moon_smile" => {
            let face = disc(0.4);
            let eye = |ex: f32| ((0.05 - ((dx - ex).powi(2) + (dy + 0.1).powi(2)).sqrt()) * 90.0).clamp(0.0, 1.0);
            let ring = (d - 0.22).abs();
            let smile = if dy > 0.05 { ((0.03 - ring) * 90.0).clamp(0.0, 1.0) } else { 0.0 };
            let cut = 1.0 - eye(-0.13).max(eye(0.13)).max(smile);
            (1.0, 0.85, 0.25, face * cut)
        }
        _ => (0.0, 0.0, 0.0, 0.0),
    };
    // свой цвет: у луны с кратерами — та же светлота, у остальных форм — ровный цвет
    let (r, g, b) = match col {
        Some((cr, cg, cb)) if matches!(id, "moon_full" | "moon_red" | "moon_blue") => {
            let v = r.max(g).max(b);
            (cr * v, cg * v, cb * v)
        }
        Some(c) => c,
        None => (r, g, b),
    };
    rgb(r * a, g * a, b * a)
}

/// Картинка для материала: готовый узор по id или файл PNG/JPG (прозрачное — на сером).
pub fn source_image(src: &str) -> Option<Img> {
    if is_preset(src).is_some() {
        return Some(preset(src));
    }
    let mut img = crate::xhair::load_image(src)?;
    for p in img.px.iter_mut() {
        let a = *p >> 24;
        let mix = |c: u32| (c * a + 128 * (255 - a)) / 255;
        *p = 0xFF00_0000 | mix((*p >> 16) & 0xFF) << 16 | mix((*p >> 8) & 0xFF) << 8 | mix(*p & 0xFF);
    }
    Some(img)
}

/// Подпись источника: название узора или имя файла.
pub fn source_name(src: &str) -> String {
    if src == OOF {
        return "Oof! (классика)".to_string();
    }
    if let Some(n) = is_preset(src) {
        let hex = color_hex(src);
        if let Some((_, cn)) = BODY_COLORS.iter().find(|(h, _)| *h == hex) {
            return format!("{n}, {}", cn.to_lowercase());
        }
        return n.to_string();
    }
    Path::new(src).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_else(|| "картинка".into())
}
