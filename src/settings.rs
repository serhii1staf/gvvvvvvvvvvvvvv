//! Настройки: %APPDATA%\AutoClicker\settings.ini (простые строки key=value).

use std::path::PathBuf;
use std::sync::atomic::Ordering::Relaxed;

use crate::clicker::SHARED;
use crate::filter;
use crate::weapons::{WEAPON_COUNT, SLOT_MAX, SLOT_MIN};

pub struct Settings {
    pub indicator: bool,
    pub zoom_on: bool,
    pub zoom_mode: u8,
    pub zoom_level: usize,
    pub zoom_size: usize,
    pub crosshair: bool,
    /// цветовой фильтр (индекс game::COLOR_NAMES, 0 — выкл)
    pub color: u8,
    pub rbx: crate::game::Rbx,
    /// FPS: высокий приоритет игре
    pub boost_prio: bool,
    /// FPS: притормозить фоновые программы
    pub boost_bg: bool,
    /// FPS: схема питания «Высокая производительность», пока запущена игра
    pub boost_power: bool,
    /// Память: выгружать фоновые программы из рабочей памяти (только с согласия пользователя)
    pub boost_mem: bool,
    /// сворачивать автокликер, когда запускается игра
    pub boost_min: bool,
    /// FPS: Roblox на мощной видеокарте (ноутбуки с двумя видеокартами)
    pub gpu_high: bool,
    /// FPS: выключить фоновую запись Xbox Game Bar
    pub dvr_off: bool,
    /// как было до нас (чтобы вернуть): "GameDVR_Enabled,AppCaptureEnabled"
    pub dvr_prev: String,
    /// чинить белый экран после сворачивания игры
    pub fix_white: bool,
    /// тёмная тема
    pub dark: bool,
    /// свой прицел
    pub xh: crate::xhair::Look,
    pub xh_img: String,
    /// умный подбор: следить за нагрузкой в реальном времени
    pub smart_live: bool,
    /// снять лимит 60 FPS в настройках самого Roblox
    pub fps_cap: bool,
    /// игровой режим Windows и как было до нас ("-" — не задано)
    pub game_mode: bool,
    pub gm_prev: String,
    /// ИИ: провайдер (индекс ai::PROVIDERS), ключи для каждого (хранятся только у тебя на ПК),
    /// модель ("" — авто) и подробные ответы
    pub ai_provider: usize,
    pub ai_keys: [String; 5],
    pub ai_model: String,
    pub ai_long: bool,
    /// ИИ сам включает безопасные функции программы
    pub ai_auto: bool,
    /// своя картинка прицела — курсором в Roblox
    pub rbx_cursor: bool,
    /// свои текстуры материалов Roblox: (папка материала, узор или путь к картинке)
    pub tex: Vec<(String, String)>,
    /// боковая панель свёрнута в иконки
    pub side_compact: bool,
    /// оружие по колёсику мыши (только в играх / везде)
    pub wheel: bool,
    pub wheel_game_only: bool,
    /// сколько ячеек в круге (2..=9)
    pub wheel_slots: u8,
    /// оружие в ячейках (индекс weapons::WEAPONS)
    pub wheel_icons: [u8; 9],
}

fn path() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA")?;
    Some(PathBuf::from(base).join("AutoClicker").join("settings.ini"))
}

pub fn load() -> Settings {
    let mut s = Settings { indicator: true, zoom_on: true, zoom_mode: 0, zoom_level: 1, zoom_size: 1, crosshair: true, color: 0,
        rbx: Default::default(),
        boost_prio: true,
        boost_bg: true,
        boost_power: true,
        boost_mem: false,
        boost_min: false,
        gpu_high: true,
        dvr_off: false,
        dvr_prev: String::new(),
        fix_white: true,
        dark: false,
        xh: crate::xhair::Look { style: 0, color: 0, size: 1, img_ver: 0 },
        xh_img: String::new(),
        smart_live: true,
        fps_cap: false,
        game_mode: false,
        gm_prev: String::new(),
        ai_provider: 0,
        ai_keys: Default::default(),
        ai_model: String::new(),
        ai_long: false,
        ai_auto: true,
        rbx_cursor: false,
        tex: Vec::new(),
        side_compact: false,
        wheel: false,
        wheel_game_only: true,
        wheel_slots: 4,
        wheel_icons: [0, 1, 2, 3, 4, 6, 6, 0, 0],
    };
    let Some(p) = path() else { return s };
    let Ok(text) = std::fs::read_to_string(p) else { return s };
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        let k = k.trim();
        let v = v.trim();
        if k == "target" {
            filter::set_target(v);
            continue;
        }
        if k == "xh_img" {
            s.xh_img = v.to_string();
            continue;
        }
        if k == "dvr_prev" {
            s.dvr_prev = v.to_string();
            continue;
        }
        if k == "gm_prev" {
            s.gm_prev = v.to_string();
            continue;
        }
        if k == "ai_key" {
            // старый формат (v2.7): один ключ — кладём к своему провайдеру
            if let Some(i) = crate::ai::key_provider(v) {
                s.ai_keys[i] = v.to_string();
                s.ai_provider = i;
            }
            continue;
        }
        if let Some(i) = k.strip_prefix("ai_key").and_then(|n| n.parse::<usize>().ok()) {
            if i < 5 {
                s.ai_keys[i] = v.to_string();
            }
            continue;
        }
        if let Some(m) = k.strip_prefix("tex_") {
            if !v.is_empty() && crate::rbxtex::known(m) {
                s.tex.push((m.to_string(), v.to_string()));
            }
            continue;
        }
        if k == "ai_model" {
            s.ai_model = v.to_string();
            continue;
        }
        let n = v.parse::<u32>().ok();
        match (k, n) {
            ("interval", Some(n)) if (1..=crate::MAX_INTERVAL).contains(&n) => {
                SHARED.interval_ms.store(n, Relaxed)
            }
            ("hotkey", Some(n)) if crate::keys::allowed(n) => SHARED.hotkey.store(n, Relaxed),
            // "mode" (с v2.1): 0 — держу ЛКМ, 1 — клавиша вкл/выкл, 2 — держу клавишу.
            // Старый ключ "trigger" из v2.0 намеренно игнорируем: по умолчанию теперь «держу ЛКМ».
            ("mode", Some(n)) if n <= 2 => SHARED.trigger.store(n as u8, Relaxed),
            ("button", Some(n)) if n <= 2 => SHARED.button.store(n as u8, Relaxed),
            ("action", Some(n)) if n <= 1 => SHARED.action.store(n as u8, Relaxed),
            ("indicator", Some(n)) => s.indicator = n != 0,
            ("zoom", Some(n)) => s.zoom_on = n != 0,
            ("zoom_mode", Some(n)) if n <= 1 => s.zoom_mode = n as u8,
            ("zoom_level", Some(n)) if (n as usize) < crate::zoom::LEVELS.len() => s.zoom_level = n as usize,
            ("zoom_size", Some(n)) if (n as usize) < crate::zoom::SIZES.len() => s.zoom_size = n as usize,
            ("crosshair", Some(n)) => s.crosshair = n != 0,
            ("game_clicks", Some(n)) => SHARED.game_clicks.store(n != 0, Relaxed),
            ("color", Some(n)) if (n as usize) < crate::game::COLOR_NAMES.len() => s.color = n as u8,
            ("rb_quality", Some(n)) if n <= 3 => s.rbx.quality = n as u8,
            ("rb_textures", Some(n)) if n <= 3 => s.rbx.textures = n as u8,
            ("rb_msaa", Some(n)) if n <= 3 => s.rbx.msaa = n as u8,
            ("rb_grass", Some(n)) => s.rbx.no_grass = n != 0,
            ("rb_sky", Some(n)) => s.rbx.gray_sky = n != 0,
            ("rb_detail", Some(n)) => s.rbx.low_detail = n != 0,
            ("rb_renderer", Some(n)) if n <= 3 => s.rbx.renderer = n as u8,
            ("rb_nodpi", Some(n)) => s.rbx.no_dpi = n != 0,
            ("rb_light", Some(n)) => s.rbx.pause_light = n != 0,
            ("rb_fullscreen", Some(n)) => s.rbx.exclusive_fs = n != 0,
            ("boost_prio", Some(n)) => s.boost_prio = n != 0,
            ("boost_bg", Some(n)) => s.boost_bg = n != 0,
            ("boost_power", Some(n)) => s.boost_power = n != 0,
            ("boost_mem", Some(n)) => s.boost_mem = n != 0,
            ("boost_min", Some(n)) => s.boost_min = n != 0,
            ("gpu_high", Some(n)) => s.gpu_high = n != 0,
            ("dvr_off", Some(n)) => s.dvr_off = n != 0,
            ("fix_white", Some(n)) => s.fix_white = n != 0,
            ("dark", Some(n)) => s.dark = n != 0,
            ("smart_live", Some(n)) => s.smart_live = n != 0,
            ("fps_cap", Some(n)) => s.fps_cap = n != 0,
            ("game_mode", Some(n)) => s.game_mode = n != 0,
            ("ai_auto", Some(n)) => s.ai_auto = n != 0,
            ("ai_long", Some(n)) => s.ai_long = n != 0,
            ("ai_provider", Some(n)) if n < 5 => s.ai_provider = n as usize,
            ("rbx_cursor", Some(n)) => s.rbx_cursor = n != 0,
            ("side_compact", Some(n)) => s.side_compact = n != 0,
            ("wheel", Some(n)) => s.wheel = n != 0,
            ("wheel_game", Some(n)) => s.wheel_game_only = n != 0,
            ("wheel_slots", Some(n)) if (SLOT_MIN..=SLOT_MAX).contains(&(n as u8)) => s.wheel_slots = n as u8,
            ("wheel_icons", Some(_)) => {
                let icons: Vec<u8> = v.split(',').filter_map(|t| t.trim().parse::<u8>().ok()).collect();
                for (i, ic) in icons.iter().take(9).enumerate() {
                    s.wheel_icons[i] = (*ic).min((WEAPON_COUNT - 1) as u8);
                }
            }
            ("turbo", Some(n)) => SHARED.turbo.store(n != 0, Relaxed),
            ("xh_style", Some(n)) if n <= 4 => s.xh.style = n as u8,
            ("xh_color", Some(n)) if n <= 5 => s.xh.color = n as u8,
            ("xh_size", Some(n)) if n <= 2 => s.xh.size = n as u8,
            ("only_target", Some(n)) => filter::ONLY_TARGET.store(n != 0, Relaxed),
            ("hidden_cursor", Some(n)) => filter::HIDDEN_CURSOR_ONLY.store(n != 0, Relaxed),
            _ => {}
        }
    }
    s
}

pub fn save(s: &Settings) {
    let Some(p) = path() else { return };
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let text = format!(
        "interval={}\r\nhotkey={}\r\nmode={}\r\nbutton={}\r\naction={}\r\nindicator={}\r\n\
         zoom={}\r\nzoom_mode={}\r\nzoom_level={}\r\nzoom_size={}\r\ncrosshair={}\r\n\
         only_target={}\r\nhidden_cursor={}\r\ngame_clicks={}\r\ncolor={}\r\n\
         rb_quality={}\r\nrb_textures={}\r\nrb_msaa={}\r\nrb_grass={}\r\nrb_sky={}\r\nrb_detail={}\r\n\
         rb_renderer={}\r\nrb_nodpi={}\r\nrb_light={}\r\nrb_fullscreen={}\r\n\
         boost_prio={}\r\nboost_bg={}\r\nboost_power={}\r\nboost_min={}\r\nboost_mem={}\r\n\
         gpu_high={}\r\ndvr_off={}\r\ndvr_prev={}\r\nfix_white={}\r\ndark={}\r\nturbo={}\r\n\
         xh_style={}\r\nxh_color={}\r\nxh_size={}\r\nxh_img={}\r\nsmart_live={}\r\n\
         target={}\r\n",
        SHARED.interval_ms.load(Relaxed),
        SHARED.hotkey.load(Relaxed),
        SHARED.trigger.load(Relaxed),
        SHARED.button.load(Relaxed),
        SHARED.action.load(Relaxed),
        s.indicator as u8,
        s.zoom_on as u8,
        s.zoom_mode,
        s.zoom_level,
        s.zoom_size,
        s.crosshair as u8,
        filter::ONLY_TARGET.load(Relaxed) as u8,
        filter::HIDDEN_CURSOR_ONLY.load(Relaxed) as u8,
        SHARED.game_clicks.load(Relaxed) as u8,
        s.color,
        s.rbx.quality,
        s.rbx.textures,
        s.rbx.msaa,
        s.rbx.no_grass as u8,
        s.rbx.gray_sky as u8,
        s.rbx.low_detail as u8,
        s.rbx.renderer,
        s.rbx.no_dpi as u8,
        s.rbx.pause_light as u8,
        s.rbx.exclusive_fs as u8,
        s.boost_prio as u8,
        s.boost_bg as u8,
        s.boost_power as u8,
        s.boost_min as u8,
        s.boost_mem as u8,
        s.gpu_high as u8,
        s.dvr_off as u8,
        s.dvr_prev,
        s.fix_white as u8,
        s.dark as u8,
        SHARED.turbo.load(Relaxed) as u8,
        s.xh.style,
        s.xh.color,
        s.xh.size,
        s.xh_img,
        s.smart_live as u8,
        filter::target(),
    );
    let text = format!(
        "{text}fps_cap={}\r\ngame_mode={}\r\ngm_prev={}\r\nai_auto={}\r\nrbx_cursor={}\r\n\
         ai_provider={}\r\nai_model={}\r\nai_long={}\r\n",
        s.fps_cap as u8,
        s.game_mode as u8,
        s.gm_prev,
        s.ai_auto as u8,
        s.rbx_cursor as u8,
        s.ai_provider,
        s.ai_model.trim(),
        s.ai_long as u8,
    );
    let mut text = format!(
        "{text}side_compact={}\r\nwheel={}\r\nwheel_game={}\r\nwheel_slots={}\r\nwheel_icons={}\r\n",
        s.side_compact as u8,
        s.wheel as u8,
        s.wheel_game_only as u8,
        s.wheel_slots,
        s.wheel_icons.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(","),
    );
    for (i, k) in s.ai_keys.iter().enumerate() {
        if !k.trim().is_empty() {
            text += &format!("ai_key{i}={}\r\n", k.trim());
        }
    }
    for (m, src) in &s.tex {
        text += &format!("tex_{m}={src}\r\n");
    }
    let _ = std::fs::write(p, text);
}
