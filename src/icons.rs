//! Векторные иконки (PNG, 96px) — заменяют ручную GDI-рисовку.
//! Два варианта: «-k» (тёмные чернила, для светлых карточек и золотистого «выбрано» в тёмной теме)
//! и «-p» (светлая «бумага», для тёмных карточек и «выбрано» в светлой теме).
//! include_bytes! — встроены в exe, ничего не грузим с диска.

use crate::gfx::{dark, Img};
use crate::rbxinfo::decode_image;
use std::collections::HashMap;
use std::sync::Mutex;

struct Entry {
    img: Img,
}

static CACHE: Mutex<Option<HashMap<(&'static str, bool, i32), Img>>> = Mutex::new(None);

const FILES: &[(&str, &[u8], &[u8])] = &[
    ("mouse", include_bytes!("../assets/icons/mouse-k.png"), include_bytes!("../assets/icons/mouse-p.png")),
    ("zoom", include_bytes!("../assets/icons/zoom-k.png"), include_bytes!("../assets/icons/zoom-p.png")),
    ("where", include_bytes!("../assets/icons/where-k.png"), include_bytes!("../assets/icons/where-p.png")),
    ("gfx", include_bytes!("../assets/icons/gfx-k.png"), include_bytes!("../assets/icons/gfx-p.png")),
    ("fps", include_bytes!("../assets/icons/fps-k.png"), include_bytes!("../assets/icons/fps-p.png")),
    ("xhair", include_bytes!("../assets/icons/xhair-k.png"), include_bytes!("../assets/icons/xhair-p.png")),
    ("spark", include_bytes!("../assets/icons/spark-k.png"), include_bytes!("../assets/icons/spark-p.png")),
    ("ai", include_bytes!("../assets/icons/ai-k.png"), include_bytes!("../assets/icons/ai-p.png")),
    ("rec", include_bytes!("../assets/icons/rec-k.png"), include_bytes!("../assets/icons/rec-p.png")),
    ("disk", include_bytes!("../assets/icons/disk-k.png"), include_bytes!("../assets/icons/disk-p.png")),
    ("shield", include_bytes!("../assets/icons/shield-k.png"), include_bytes!("../assets/icons/shield-p.png")),
    ("gear", include_bytes!("../assets/icons/gear-k.png"), include_bytes!("../assets/icons/gear-p.png")),
    ("sun", include_bytes!("../assets/icons/sun-k.png"), include_bytes!("../assets/icons/sun-p.png")),
    ("moon", include_bytes!("../assets/icons/moon-k.png"), include_bytes!("../assets/icons/moon-p.png")),
];

/// Иконка по имени; `selected` — рисуется на тёмной/золотистой карточке «выбрано».
/// Подбирает вариант по текущей теме и кэширует уменьшенную копию под `size`.
pub fn get(name: &'static str, selected: bool, size: i32) -> Option<Img> {
    if size <= 0 {
        return None;
    }
    let use_k = !dark() != selected;
    let mut g = CACHE.lock().ok()?;
    let map = g.get_or_insert_with(HashMap::new);
    if let Some(im) = map.get(&(name, use_k, size)) {
        return Some(im.clone());
    }
    let src = FILES.iter().find(|(n, _, _)| *n == name)?;
    let bytes = if use_k { src.1 } else { src.2 };
    let img = decode_image(bytes)?;
    let im = if img.w != size { img.fit(size, size) } else { img };
    map.insert((name, use_k, size), im.clone());
    Some(im)
}

/// Имя иконки вкладки по её индексу (10 — оружие: иконка не нужна).
pub fn tab_name(idx: usize) -> Option<&'static str> {
    Some(match idx {
        0 => "mouse",
        1 => "zoom",
        2 => "where",
        3 => "gfx",
        4 => "fps",
        5 => "xhair",
        6 => "spark",
        7 => "ai",
        8 => "rec",
        9 => "disk",
        11 => "shield",
        _ => return None,
    })
}
