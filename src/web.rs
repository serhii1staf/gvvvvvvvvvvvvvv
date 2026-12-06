//! Интернет для ИИ-помощника: поиск (Bing, запасной — DuckDuckGo), поиск видео на YouTube и чтение
//! страниц (у видео YouTube — название, канал, описание и, если есть, субтитры). ИИ пишет команду
//! [[search:…]], [[youtube:…]] или [[read:ссылка]] — программа выполняет и отдаёт ему результат.
//! Ключи не нужны.

use crate::net::request;

const UA: &str = "User-Agent: Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36";

fn enc(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => o.push(b as char),
            b' ' => o.push('+'),
            _ => o.push_str(&format!("%{b:02X}")),
        }
    }
    o
}

fn dec_pct(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let hx = |c: u8| (c as char).to_digit(16);
            if let (Some(h), Some(l)) = (hx(b[i + 1]), hx(b[i + 2])) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(if b[i] == b'+' { b' ' } else { b[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn get(url: &str) -> Option<String> {
    let url = if let Some(r) = url.strip_prefix("http://") { format!("https://{r}") } else { url.to_string() };
    let h = [
        UA.to_string(),
        "Accept-Language: ru-RU,ru;q=0.9,en;q=0.8".to_string(),
        // YouTube в Европе иначе показывает страницу согласия на cookie
        "Cookie: CONSENT=YES+1; SOCS=CAI".to_string(),
    ];
    match request("GET", &url, &h, None, 15_000) {
        Some((200, b)) => Some(String::from_utf8_lossy(&b).into_owned()),
        _ => None,
    }
}

/// &amp; &lt; &#39; … → символы.
pub fn entities(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        o.push_str(&rest[..i]);
        let after = &rest[i..];
        let end = after.find(';').filter(|e| *e <= 10);
        match end {
            Some(e) => {
                let ent = &after[1..e];
                let ch = match ent {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    "nbsp" => Some(' '),
                    _ if ent.starts_with("#x") => u32::from_str_radix(&ent[2..], 16).ok().and_then(char::from_u32),
                    _ if ent.starts_with('#') => ent[1..].parse::<u32>().ok().and_then(char::from_u32),
                    _ => None,
                };
                match ch {
                    Some(c) => {
                        o.push(c);
                        rest = &after[e + 1..];
                    }
                    None => {
                        o.push('&');
                        rest = &after[1..];
                    }
                }
            }
            None => {
                o.push('&');
                rest = &after[1..];
            }
        }
    }
    o.push_str(rest);
    o
}

fn strip_tags(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    let mut inside = false;
    for c in s.chars() {
        match c {
            '<' => inside = true,
            '>' => {
                inside = false;
                o.push(' ');
            }
            _ if !inside => o.push(c),
            _ => {}
        }
    }
    entities(&o).split_whitespace().collect::<Vec<_>>().join(" ")
}

fn between<'a>(s: &'a str, a: &str, b: &str) -> Option<&'a str> {
    let i = s.find(a)? + a.len();
    let j = s[i..].find(b)? + i;
    Some(&s[i..j])
}

/// Поиск в интернете: (заголовок, ссылка, описание).
pub fn search(q: &str) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    if let Some(x) = get(&format!("https://www.bing.com/search?format=rss&setlang=ru&q={}", enc(q))) {
        for item in x.split("<item>").skip(1).take(8) {
            let t = between(item, "<title>", "</title>").map(strip_tags).unwrap_or_default();
            let l = between(item, "<link>", "</link>").map(|s| entities(s.trim())).unwrap_or_default();
            let d = between(item, "<description>", "</description>").map(strip_tags).unwrap_or_default();
            if !t.is_empty() && l.starts_with("http") {
                out.push((t, l, d));
            }
        }
    }
    if out.is_empty() {
        if let Some(x) = get(&format!("https://html.duckduckgo.com/html/?q={}", enc(q))) {
            for part in x.split("class=\"result__a\"").skip(1).take(8) {
                let href = between(part, "href=\"", "\"").unwrap_or("");
                let link = match href.find("uddg=") {
                    Some(i) => dec_pct(href[i + 5..].split('&').next().unwrap_or("")),
                    None => entities(href),
                };
                let title = between(part, ">", "</a>").map(strip_tags).unwrap_or_default();
                let snip = between(part, "result__snippet", "</a>").map(|s| strip_tags(s.trim_start_matches(|c: char| c != '>').trim_start_matches('>'))).unwrap_or_default();
                if !title.is_empty() && link.starts_with("http") {
                    out.push((title, link, snip));
                }
            }
        }
    }
    out
}

fn text_of(v: &serde_json::Value) -> String {
    if let Some(s) = v.get("simpleText").and_then(|x| x.as_str()) {
        return s.to_string();
    }
    v.get("runs")
        .and_then(|r| r.as_array())
        .map(|a| a.iter().filter_map(|x| x.get("text").and_then(|t| t.as_str())).collect::<String>())
        .unwrap_or_default()
}

fn find_key<'a>(v: &'a serde_json::Value, key: &str, out: &mut Vec<&'a serde_json::Value>, limit: usize) {
    if out.len() >= limit {
        return;
    }
    match v {
        serde_json::Value::Object(m) => {
            for (k, x) in m {
                if k == key {
                    out.push(x);
                    if out.len() >= limit {
                        return;
                    }
                } else {
                    find_key(x, key, out, limit);
                }
            }
        }
        serde_json::Value::Array(a) => {
            for x in a {
                find_key(x, key, out, limit);
            }
        }
        _ => {}
    }
}

/// Первый JSON после `marker`, в котором есть ключ `key` (маркер встречается на странице несколько раз).
fn json_with(page: &str, marker: &str, key: &str) -> Option<serde_json::Value> {
    let mut from = 0;
    for _ in 0..8 {
        let i = page[from..].find(marker)? + from;
        from = i + marker.len();
        if let Some(v) = json_after(&page[i..], marker) {
            if v.get(key).is_some() {
                return Some(v);
            }
        }
    }
    None
}

fn json_after(page: &str, marker: &str) -> Option<serde_json::Value> {
    let i = page.find(marker)? + marker.len();
    let s = &page[i..];
    // сразу после маркера должно идти «= {» / «": {» — иначе это упоминание, а не данные
    let lead = s.trim_start_matches(|c: char| c == ' ' || c == '=' || c == '"' || c == ':' || c == ']');
    if !lead.starts_with('{') {
        return None;
    }
    let s = &s[s.find('{')?..];
    // вырезаем объект по балансу скобок (с учётом строк)
    let (mut depth, mut in_str, mut esc) = (0i32, false, false);
    for (k, c) in s.char_indices() {
        if in_str {
            if esc {
                esc = false;
            } else if c == '\\' {
                esc = true;
            } else if c == '"' {
                in_str = false;
            }
            continue;
        }
        match c {
            '"' => in_str = true,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return serde_json::from_str(&s[..=k]).ok();
                }
            }
            _ => {}
        }
    }
    None
}

/// Видео на YouTube: (название, ссылка, канал, длина, просмотры).
pub fn youtube(q: &str) -> Vec<(String, String, String, String, String)> {
    let mut out = Vec::new();
    let Some(page) = get(&format!("https://www.youtube.com/results?hl=ru&search_query={}", enc(q))) else { return out };
    let Some(data) = json_with(&page, "ytInitialData", "contents") else { return out };
    let mut found = Vec::new();
    find_key(&data, "videoRenderer", &mut found, 8);
    for v in found {
        let Some(id) = v.get("videoId").and_then(|x| x.as_str()) else { continue };
        out.push((
            v.get("title").map(text_of).unwrap_or_default(),
            format!("https://www.youtube.com/watch?v={id}"),
            v.get("ownerText").map(text_of).unwrap_or_default(),
            v.get("lengthText").map(text_of).unwrap_or_default(),
            v.get("viewCountText").map(text_of).unwrap_or_default(),
        ));
    }
    out
}

/// Прочитать страницу (до ~6000 символов). У видео YouTube — данные видео и субтитры.
pub fn read(url: &str) -> Result<String, String> {
    let url = url.trim();
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("нужна ссылка https://".into());
    }
    let page = get(url).ok_or("страница не открылась")?;
    if url.contains("youtube.com/watch") || url.contains("youtu.be/") {
        let pr = json_with(&page, "ytInitialPlayerResponse", "videoDetails").unwrap_or_default();
        let mut d = pr.get("videoDetails").cloned().unwrap_or_default();
        if d.get("title").is_none() {
            // запасной путь: oEmbed даёт хотя бы название и канал
            let o = get(&format!("https://www.youtube.com/oembed?format=json&url={}", enc(url)))
                .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
                .ok_or("YouTube не отдал данные видео")?;
            d = serde_json::json!({
                "title": o.get("title").cloned().unwrap_or_default(),
                "author": o.get("author_name").cloned().unwrap_or_default(),
            });
        }
        let s = |k: &str| d.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
        let secs: u64 = s("lengthSeconds").parse().unwrap_or(0);
        let mut txt = format!(
            "Видео: {}\nКанал: {}\nДлина: {}:{:02}\nПросмотров: {}\nОписание: {}\n",
            s("title"),
            s("author"),
            secs / 60,
            secs % 60,
            s("viewCount"),
            s("shortDescription").chars().take(1500).collect::<String>()
        );
        // субтитры (если YouTube их отдаёт без входа)
        let mut tracks = Vec::new();
        find_key(&pr, "captionTracks", &mut tracks, 1);
        if let Some(arr) = tracks.first().and_then(|t| t.as_array()) {
            let pick = arr
                .iter()
                .find(|t| t.get("languageCode").and_then(|x| x.as_str()) == Some("ru"))
                .or_else(|| arr.first());
            if let Some(base) = pick.and_then(|t| t.get("baseUrl")).and_then(|x| x.as_str()) {
                if let Some(xml) = get(&format!("{}&fmt=srv1", base.replace("\\u0026", "&"))) {
                    let words = strip_tags(&xml.replace("</text>", " </text>"));
                    if !words.is_empty() {
                        txt += &format!("Субтитры (начало): {}\n", words.chars().take(3500).collect::<String>());
                    }
                }
            }
        }
        return Ok(txt);
    }
    // обычная страница: без скриптов, стилей и меню
    let mut body = page.clone();
    for tag in ["script", "style", "noscript", "svg", "nav", "footer", "header"] {
        loop {
            let open = format!("<{tag}");
            let close = format!("</{tag}>");
            let Some(a) = body.find(&open) else { break };
            match body[a..].find(&close) {
                Some(b) => body.replace_range(a..a + b + close.len(), " "),
                None => {
                    body.truncate(a);
                    break;
                }
            }
        }
    }
    let title = between(&page, "<title>", "</title>").map(strip_tags).unwrap_or_default();
    let text = strip_tags(&body);
    if text.len() < 40 {
        return Err("на странице почти нет текста".into());
    }
    Ok(format!("Страница: {title}\n{}", text.chars().take(6000).collect::<String>()))
}

/// Выполнить команду ИИ: "search:…", "youtube:…", "read:…" → (что показать в чате, текст для ИИ).
pub fn run(cmd: &str) -> (String, String) {
    if let Some(q) = cmd.strip_prefix("search:") {
        let q = q.trim();
        let r = search(q);
        let note = format!("🔎 Ищу в интернете: «{q}» — нашёл {}", r.len());
        let mut t = format!("Результаты поиска «{q}»:\n");
        for (i, (title, link, d)) in r.iter().enumerate() {
            t += &format!("{}. {title} — {link}\n   {}\n", i + 1, d.chars().take(300).collect::<String>());
        }
        if r.is_empty() {
            t += "ничего не нашлось (поиск недоступен)\n";
        }
        (note, t)
    } else if let Some(q) = cmd.strip_prefix("youtube:") {
        let q = q.trim();
        let r = youtube(q);
        let note = format!("▶ Ищу на YouTube: «{q}» — нашёл {}", r.len());
        let mut t = format!("Видео YouTube по запросу «{q}»:\n");
        for (i, (title, link, ch, len, views)) in r.iter().enumerate() {
            t += &format!("{}. {title} — {ch}, {len}, {views} — {link}\n", i + 1);
        }
        if r.is_empty() {
            t += "ничего не нашлось (YouTube недоступен)\n";
        }
        (note, t)
    } else if let Some(u) = cmd.strip_prefix("read:") {
        let u = u.trim();
        let short: String = u.chars().take(60).collect();
        match read(u) {
            Ok(t) => (format!("📖 Читаю: {short}"), format!("Содержимое {u}:\n{t}")),
            Err(e) => (format!("📖 Не открылось: {short} ({e})"), format!("Страница {u} не открылась: {e}\n")),
        }
    } else {
        (String::new(), String::new())
    }
}

/// Проверка в CI: `--web-test out.txt`.
pub fn self_test(out: &str) {
    let s = search("Roblox FPS unlocker official");
    let y = youtube("roblox sniper montage");
    let r = y.first().map(|v| read(&v.1).map(|t| t.chars().take(200).collect::<String>()).unwrap_or_else(|e| format!("ERR {e}")));
    let txt = format!(
        "SEARCH {} :: {} || YOUTUBE {} :: {} || READ {}",
        s.len(),
        s.iter().take(2).map(|x| format!("{} ({})", x.0, x.1)).collect::<Vec<_>>().join(" | "),
        y.len(),
        y.iter().take(2).map(|x| format!("{} ({}, {})", x.0, x.2, x.3)).collect::<Vec<_>>().join(" | "),
        r.unwrap_or_default().replace('\n', " / ")
    );
    let _ = std::fs::write(out, txt);
}
