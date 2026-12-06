//! Настоящий ИИ-помощник: большие языковые модели через бесплатные API.
//! Провайдеры: без ключа (Pollinations), Groq, Google Gemini, OpenRouter, Cerebras — у каждого свой ключ.
//! ИИ видит только характеристики ПК, нагрузку и настройки программы — больше ничего не отправляем.
//! Он может включать функции программы командами [[apply:…]] и рисовать картинки [[draw:…]] —
//! только из безопасного списка.

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::Instant;

use windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::net::{post_json, request};

pub const WM_APP_AI: u32 = 0x8000 + 22;

#[derive(Clone, Copy, PartialEq)]
pub enum Role {
    User,
    Ai,
    /// подсказка/предупреждение от программы
    Note,
}

#[derive(Clone)]
pub struct Msg {
    pub role: Role,
    pub text: String,
}

/// Провайдер: (название, подпись, адрес API, модели по порядку «от сильной», где взять ключ, описание)
pub struct Provider {
    pub name: &'static str,
    pub sub: &'static str,
    pub base: &'static str,
    pub prefer: &'static [&'static str],
    pub key_url: &'static str,
    pub info: &'static str,
}

pub const PROVIDERS: [Provider; 5] = [
    Provider {
        name: "Без ключа",
        sub: "сразу работает",
        base: "https://text.pollinations.ai/openai",
        prefer: &["openai"],
        key_url: "",
        info: "Бесплатный открытый сервер Pollinations — ничего вводить не надо. Иногда бывает занят или медленный, \
               тогда возьми бесплатный ключ у Groq или Gemini (вход через Google, 1 минута).",
    },
    Provider {
        name: "Groq",
        sub: "очень быстрый",
        base: "https://api.groq.com/openai/v1",
        prefer: &["openai/gpt-oss-120b", "moonshotai/kimi-k2", "llama-3.3-70b-versatile", "qwen", "llama"],
        key_url: "https://console.groq.com/keys",
        info: "Бесплатно: GPT-OSS 120B, Kimi K2, Llama 3.3 70B и другие. Отвечает почти мгновенно, бесплатный \
               лимит — сотни запросов в день. Ключ начинается с gsk_.",
    },
    Provider {
        name: "Gemini",
        sub: "Google, умный",
        base: "https://generativelanguage.googleapis.com/v1beta/openai",
        prefer: &["gemini-2.5-flash", "gemini-flash-latest", "gemini-2.5-pro", "gemini-2.0-flash", "flash"],
        key_url: "https://aistudio.google.com/apikey",
        info: "Модели Google Gemini (Flash — быстрая, Pro — самая умная, но с маленьким дневным лимитом). \
               Ключ бесплатный в Google AI Studio, начинается с AIza.",
    },
    Provider {
        name: "OpenRouter",
        sub: "много моделей",
        base: "https://openrouter.ai/api/v1",
        prefer: &["deepseek-chat-v3", "deepseek-r1", "qwen3", "llama-3.3-70b-instruct", "gemini", ":free"],
        key_url: "https://openrouter.ai/keys",
        info: "Десятки бесплатных моделей сразу: DeepSeek, Qwen, Llama, Gemma… (показываю только бесплатные, \
               с пометкой :free). Бесплатный лимит небольшой в день. Ключ начинается с sk-or-.",
    },
    Provider {
        name: "Cerebras",
        sub: "быстрый",
        base: "https://api.cerebras.ai/v1",
        prefer: &["gpt-oss-120b", "qwen-3-235b", "llama-3.3-70b", "qwen", "llama"],
        key_url: "https://cloud.cerebras.ai",
        info: "Очень быстрые большие модели (GPT-OSS 120B, Qwen 3 235B, Llama). Бесплатный дневной лимит. \
               Ключ начинается с csk-.",
    },
];

/// С чем задавать вопрос.
#[derive(Clone, Default)]
pub struct Cfg {
    pub provider: usize,
    pub key: String,
    /// "" — авто (самая сильная из доступных)
    pub model: String,
    /// подробные ответы
    pub long: bool,
}

pub static CHAT: Mutex<Vec<Msg>> = Mutex::new(Vec::new());
/// Команды, которые ИИ попросил выполнить (забирает окно).
pub static ACTIONS: Mutex<Vec<String>> = Mutex::new(Vec::new());
pub static BUSY: AtomicBool = AtomicBool::new(false);
/// Какая модель ответила последней — для подписи в окне.
pub static MODEL: Mutex<String> = Mutex::new(String::new());
/// Результат «Проверить ключ».
pub static TEST: Mutex<String> = Mutex::new(String::new());
pub static TESTING: AtomicBool = AtomicBool::new(false);
/// Список моделей выбранного провайдера: (провайдер, модели).
pub static MODELS: Mutex<(usize, Vec<String>)> = Mutex::new((usize::MAX, Vec::new()));
/// Нарисованная ИИ картинка (путь к файлу) — забирает окно.
pub static DRAWN: Mutex<Option<Result<String, String>>> = Mutex::new(None);
static HWND: AtomicIsize = AtomicIsize::new(0);
/// Выбранная «авто»-модель у провайдера (чтобы не спрашивать список каждый раз).
static CHOSEN: Mutex<Option<(String, String)>> = Mutex::new(None);

/// Безопасные действия, которые ИИ может включить сам. (id, что делает)
pub const ACTION_LIST: [(&str, &str); 9] = [
    ("smart", "подобрать всё под этот ПК: графика Roblox + всё ускорение Windows"),
    ("maxfps", "графика Roblox «Максимум FPS» (самая лёгкая)"),
    ("fpscap", "снять лимит 60 FPS в Roblox (лимит под частоту экрана, минимум 144)"),
    ("boost", "включить ускорение: приоритет игре, притормозить фон, мощная видеокарта, без записи Game Bar"),
    ("quiet", "тихий режим: не включать «Высокую производительность» — кулеры тише, FPS чуть меньше"),
    ("gamemode", "включить игровой режим Windows"),
    ("xhair", "включить прицел-точку посередине экрана"),
    ("undo", "вернуть всё как было до программы"),
    ("restart", "посоветовать перезапустить Roblox, чтобы графика применилась (кнопка, не сам)"),
];

pub fn init(hwnd: isize) {
    HWND.store(hwnd, Relaxed);
    if let Ok(mut c) = CHAT.lock() {
        if c.is_empty() {
            c.push(Msg {
                role: Role::Ai,
                text: "Привет! Я ИИ-помощник — настоящая нейросеть. Отвечаю на любые вопросы (игры, учёба, ПК, \
                       что угодно), вижу характеристики твоего ПК и настройки программы, могу сам включить нужные \
                       функции и нарисовать картинку для прицела или курсора («нарисуй прицел-череп»). \
                       Модель и ключ — кнопка «⚙ Ключ и модель» справа внизу."
                    .into(),
            });
        }
    }
}

pub fn push(role: Role, text: impl Into<String>) {
    if let Ok(mut c) = CHAT.lock() {
        c.push(Msg { role, text: text.into() });
        let n = c.len();
        if n > 80 {
            c.drain(..n - 80);
        }
    }
    notify();
}

fn notify() {
    let h = HWND.load(Relaxed);
    if h != 0 {
        unsafe {
            PostMessageW(h as _, WM_APP_AI, 0, 0);
        }
    }
}

pub fn clear() {
    if let Ok(mut c) = CHAT.lock() {
        c.clear();
    }
    init(HWND.load(Relaxed));
    notify();
}

/// Похоже на ключ API? → какой провайдер.
pub fn key_provider(s: &str) -> Option<usize> {
    let s = s.trim();
    if s.contains(' ') || s.len() < 20 {
        return None;
    }
    if s.starts_with("gsk_") {
        Some(1)
    } else if s.starts_with("AIza") {
        Some(2)
    } else if s.starts_with("sk-or-") {
        Some(3)
    } else if s.starts_with("csk-") {
        Some(4)
    } else {
        None
    }
}

/// Список моделей провайдера (без картинок, озвучки и т.п.).
fn list_models(p: &Provider, key: &str) -> Result<Vec<String>, String> {
    let auth = vec![format!("Authorization: Bearer {}", key.trim())];
    let Some((code, body)) = request("GET", &format!("{}/models", p.base), &auth, None, 15000) else {
        return Err("нет связи (проверь интернет)".into());
    };
    if code == 401 || code == 403 {
        return Err(format!("ключ не подошёл ({code})"));
    }
    if code != 200 {
        return Err(format!("ошибка {code}"));
    }
    let j: serde_json::Value = serde_json::from_slice(&body).map_err(|_| "непонятный ответ".to_string())?;
    let free_only = p.base.contains("openrouter");
    let mut ids: Vec<String> = j
        .get("data")
        .and_then(|d| d.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|m| m.get("id")?.as_str().map(|s| s.trim_start_matches("models/").to_string()))
                .filter(|id| {
                    let l = id.to_lowercase();
                    ![
                        "whisper", "tts", "guard", "embed", "image", "vision", "audio", "live", "veo", "imagen", "orpheus",
                        "safety", "aqa", "learnlm", "-exp-", "native-audio",
                    ]
                    .iter()
                    .any(|b| l.contains(b))
                        && (!free_only || l.ends_with(":free"))
                })
                .collect()
        })
        .unwrap_or_default();
    // сначала самые сильные из списка предпочтений, дальше остальные по алфавиту
    ids.sort();
    ids.dedup();
    let mut out: Vec<String> = Vec::new();
    for pref in p.prefer {
        for id in &ids {
            if id.contains(pref) && !out.contains(id) {
                out.push(id.clone());
            }
        }
    }
    for id in ids {
        if !out.contains(&id) {
            out.push(id);
        }
    }
    Ok(out)
}

/// Модель «авто»: первая по силе из списка.
fn auto_model(p: &Provider, key: &str) -> Option<String> {
    if let Ok(c) = CHOSEN.lock() {
        if let Some((b, m)) = c.as_ref() {
            if b == p.base {
                return Some(m.clone());
            }
        }
    }
    let m = list_models(p, key).ok()?.into_iter().next()?;
    if let Ok(mut c) = CHOSEN.lock() {
        *c = Some((p.base.to_string(), m.clone()));
    }
    Some(m)
}

fn chat_once(url: &str, key: Option<&str>, model: &str, msgs: &serde_json::Value, long: bool) -> Result<String, String> {
    chat_n(url, key, model, msgs, if long { 2500 } else { 900 }, 0.6)
}

fn chat_n(url: &str, key: Option<&str>, model: &str, msgs: &serde_json::Value, max_tokens: u32, temp: f32) -> Result<String, String> {
    let mut h = Vec::new();
    if let Some(k) = key {
        h.push(format!("Authorization: Bearer {}", k.trim()));
    }
    let mut body = serde_json::json!({
        "messages": msgs,
        "temperature": temp,
        "max_tokens": max_tokens,
    });
    if !model.is_empty() {
        body["model"] = serde_json::Value::String(model.to_string());
    }
    let Some((code, resp)) = post_json(url, &h, &body, 90000) else {
        return Err("нет связи с сервером ИИ (проверь интернет)".into());
    };
    let j: serde_json::Value = serde_json::from_slice(&resp).unwrap_or(serde_json::Value::Null);
    if code == 200 {
        if let Some(t) = j.pointer("/choices/0/message/content").and_then(|v| v.as_str()) {
            let t = strip_think(t);
            if !t.is_empty() {
                return Ok(t);
            }
        }
        return Err("ИИ прислал пустой ответ — попробуй другую модель".into());
    }
    let msg = j
        .pointer("/error/message")
        .or_else(|| j.pointer("/0/error/message"))
        .or_else(|| j.get("error"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .chars()
        .take(160)
        .collect::<String>();
    Err(match code {
        401 | 403 => format!("ключ не подошёл ({code}). {msg}"),
        404 => format!("такой модели больше нет — выбери другую. {msg}"),
        429 => "бесплатный лимит на сейчас закончился — подожди минуту или выбери другую модель/провайдера".into(),
        402 if key.is_none() => "сервер без ключа пускает раз в 45 секунд — подожди минуту или возьми бесплатный ключ \
                                 (кнопка «⚙ Ключ и модель»)"
            .into(),
        _ => format!("ошибка {code}. {msg}"),
    })
}

/// Убрать «размышления» моделей вида <think>…</think>.
fn strip_think(t: &str) -> String {
    let mut s = t.to_string();
    while let Some(a) = s.find("<think>") {
        match s[a..].find("</think>") {
            Some(b) => s.replace_range(a..a + b + 8, ""),
            None => s.truncate(a),
        }
    }
    s.trim().to_string()
}

/// Задать вопрос (в отдельном потоке). `context` — данные о ПК и программе.
pub fn ask(cfg: Cfg, context: String, question: String) {
    if BUSY.swap(true, Relaxed) {
        return;
    }
    let history: Vec<Msg> = CHAT.lock().map(|c| c.clone()).unwrap_or_default();
    push(Role::User, question.clone());
    let _ = std::thread::Builder::new().name("ai".into()).spawn(move || {
        match answer(&cfg, &context, &history, &question) {
            Ok((text, model)) => {
                let (clean, acts) = split_actions(&text);
                if let Ok(mut m) = MODEL.lock() {
                    *m = model;
                }
                push(Role::Ai, if clean.is_empty() { "Готово.".to_string() } else { clean });
                if !acts.is_empty() {
                    if let Ok(mut a) = ACTIONS.lock() {
                        a.extend(acts);
                    }
                }
            }
            Err(e) => push(Role::Note, format!("⚠ {e}")),
        }
        BUSY.store(false, Relaxed);
        notify();
    });
}

fn system_prompt(context: &str, long: bool) -> String {
    let acts: String = ACTION_LIST.iter().map(|(id, d)| format!("- [[apply:{id}]] — {d}\n")).collect();
    let size = if long {
        "Отвечай подробно и по делу, можно списком; если вопрос сложный — объясняй по шагам."
    } else {
        "Отвечай коротко: 2–7 предложений или короткий список, если не просят подробнее."
    };
    format!(
        "Ты — умный универсальный ИИ-помощник внутри программы «Автокликер» для Windows. Отвечаешь на ЛЮБЫЕ \
         вопросы: игры, учёба, программирование, компьютеры, жизнь — как сильная современная нейросеть. А ещё ты \
         эксперт по этой программе (автокликер, зум, свой прицел, ускорение FPS, графика Roblox через официальный \
         список разрешённых флагов) и по ПК пользователя. Пишет школьник/геймер по-русски — отвечай по-русски, \
         на «ты», дружелюбно. {size} Без markdown-заголовков и таблиц.\n\
         ГЛАВНОЕ ПРАВИЛО — ничего не сломать и без бана: никогда не советуй читы, инжекторы, эксплойты, \
         FPS-анлокеры с записью в память, моды файлов игр и текстур, разгон, ручную правку реестра, отключение \
         антивируса или обновлений, «чистилки» и сомнительные программы. Скины/текстуры на оружие в чужой игре \
         безопасно не сделать (оружие — часть игры на сервере; подмена файлов = риск бана) — честно объясни и \
         предложи: внутриигровые скины самой игры, свой прицел/курсор из картинки, нарисовать картинку. Список \
         игроков сервера с никами и статистикой Roblox не даёт.\n\
         Шум кулеров при игре — нормально (железо работает на полную, есть защита от перегрева); если мешает — \
         предложи тихий режим.\n\
         Ты можешь сам включить функции программы: добавь в конце ответа команду (одну или несколько), программа \
         выполнит их сама. Используй, только если это реально нужно по вопросу:\n{acts}\
         - [[draw:описание на английском]] — нарисовать картинку (прицел, курсор, значок, арт) и сразу поставить \
         её своим прицелом; используй, когда просят нарисовать/сделать картинку. Описание — подробное, на \
         английском, для прицела: «centered, isolated on plain black background».\n\
         - [[montage:идея пользователя своими словами]] — ИИ-монтаж: программа сама пересмотрит записи игры \
         (вкладка «Запись»; отмеченные квадратиками, иначе последнюю), найдёт убийства, смерти и лучшие моменты \
         и соберёт ролик с заголовком, переходами и подписями. Используй, когда просят смонтировать, сделать \
         монтаж, нарезку, хайлайты, клип из записи.\n\
         Данные прямо сейчас (из программы):\n{context}"
    )
}

fn answer(cfg: &Cfg, context: &str, history: &[Msg], q: &str) -> Result<(String, String), String> {
    let mut msgs = vec![serde_json::json!({"role": "system", "content": system_prompt(context, cfg.long)})];
    // последние реплики — чтобы ИИ помнил разговор
    let tail: Vec<&Msg> = history.iter().filter(|m| m.role != Role::Note).collect();
    for m in tail.iter().skip(tail.len().saturating_sub(12)) {
        let role = if m.role == Role::User { "user" } else { "assistant" };
        msgs.push(serde_json::json!({"role": role, "content": m.text}));
    }
    msgs.push(serde_json::json!({"role": "user", "content": q}));
    let msgs = serde_json::Value::Array(msgs);

    let pi = cfg.provider.min(PROVIDERS.len() - 1);
    let p = &PROVIDERS[pi];
    if pi != 0 {
        let key = cfg.key.trim();
        if key.is_empty() {
            return Err(format!(
                "Для {} нужен ключ: нажми «⚙ Ключ и модель», затем «Получить ключ», и вставь его в поле «Ключ».",
                p.name
            ));
        }
        let model = if cfg.model.is_empty() {
            auto_model(p, key).unwrap_or_else(|| p.prefer[0].to_string())
        } else {
            cfg.model.clone()
        };
        let r = chat_once(&format!("{}/chat/completions", p.base), Some(key), &model, &msgs, cfg.long);
        if r.is_err() {
            if let Ok(mut c) = CHOSEN.lock() {
                *c = None;
            }
        }
        return r.map(|t| (t, format!("{} · {}", p.name, model)));
    }
    keyless(&msgs, cfg.long).map_err(|last| {
        format!(
            "Бесплатные серверы без ключа сейчас не отвечают ({last}). Нажми «⚙ Ключ и модель», выбери Groq или \
             Gemini и возьми бесплатный ключ — это 1 минута."
        )
    })
}

/// Без ключа: открытые бесплатные серверы по очереди (у каждого свой лимит).
fn keyless(msgs: &serde_json::Value, long: bool) -> Result<(String, String), String> {
    let mut last = String::new();
    for (url, model, name) in [
        ("https://text.pollinations.ai/openai", "openai", "Pollinations (без ключа)"),
        ("https://ai.hackclub.com/chat/completions", "", "Hack Club AI (без ключа)"),
    ] {
        match chat_once(url, None, model, msgs, long) {
            Ok(t) => return Ok((t, name.to_string())),
            Err(e) => {
                if last.is_empty() {
                    last = e;
                }
            }
        }
    }
    Err(last)
}

fn b64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut o = String::with_capacity(data.len() * 4 / 3 + 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        o.push(T[(n >> 18) as usize & 63] as char);
        o.push(T[(n >> 12) as usize & 63] as char);
        o.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        o.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    o
}

/// Модели, которые точно видят картинки, — если выбранная не видит.
fn vision_model(p: &Provider) -> Option<&'static str> {
    match p.name {
        "Groq" => Some("meta-llama/llama-4-scout-17b-16e-instruct"),
        "Gemini" => Some("gemini-2.0-flash"),
        "OpenRouter" => Some("google/gemini-2.0-flash-exp:free"),
        _ => None,
    }
}

/// Запрос для ИИ-монтажа: своя инструкция, текст и (необязательно) кадры JPEG.
/// Тот же провайдер/ключ, что в чате; без ключа — бесплатный сервер (с картинками умеет Pollinations).
pub fn complete(cfg: &Cfg, system: &str, user: &str, images: &[Vec<u8>], max_tokens: u32) -> Result<String, String> {
    let content = if images.is_empty() {
        serde_json::Value::String(user.to_string())
    } else {
        let mut parts = vec![serde_json::json!({"type": "text", "text": user})];
        for im in images {
            parts.push(serde_json::json!({
                "type": "image_url",
                "image_url": {"url": format!("data:image/jpeg;base64,{}", b64(im))}
            }));
        }
        serde_json::Value::Array(parts)
    };
    let msgs = serde_json::json!([
        {"role": "system", "content": system},
        {"role": "user", "content": content},
    ]);
    let pi = cfg.provider.min(PROVIDERS.len() - 1);
    let p = &PROVIDERS[pi];
    if pi != 0 && !cfg.key.trim().is_empty() {
        let key = cfg.key.trim();
        let model = if cfg.model.is_empty() {
            auto_model(p, key).unwrap_or_else(|| p.prefer[0].to_string())
        } else {
            cfg.model.clone()
        };
        let r = chat_n(&format!("{}/chat/completions", p.base), Some(key), &model, &msgs, max_tokens, 0.3);
        if r.is_err() && !images.is_empty() {
            // выбранная модель может не понимать картинки — пробуем ту, что точно понимает
            if let Some(vm) = vision_model(p).filter(|m| *m != model) {
                return chat_n(&format!("{}/chat/completions", p.base), Some(key), vm, &msgs, max_tokens, 0.3);
            }
        }
        return r;
    }
    let mut r = chat_n("https://text.pollinations.ai/openai", None, "openai", &msgs, max_tokens, 0.3);
    if r.is_err() && images.is_empty() {
        r = chat_n("https://ai.hackclub.com/chat/completions", None, "", &msgs, max_tokens, 0.3);
    }
    r
}

/// «Проверить»: короткий вопрос — работает ли ключ и модель, и за сколько.
pub fn test(cfg: Cfg) {
    if TESTING.swap(true, Relaxed) {
        return;
    }
    if let Ok(mut t) = TEST.lock() {
        *t = "Проверяю…".into();
    }
    notify();
    let _ = std::thread::Builder::new().name("ai-test".into()).spawn(move || {
        let t0 = Instant::now();
        let msgs = serde_json::json!([
            {"role": "system", "content": "Отвечай по-русски, очень коротко."},
            {"role": "user", "content": "Скажи «работает» и как тебя зовут (какая ты модель), одной строкой."}
        ]);
        let pi = cfg.provider.min(PROVIDERS.len() - 1);
        let p = &PROVIDERS[pi];
        let res = if pi == 0 {
            keyless(&msgs, false)
        } else if cfg.key.trim().is_empty() {
            Err("сначала вставь ключ".into())
        } else {
            let model = if cfg.model.is_empty() {
                auto_model(p, &cfg.key).unwrap_or_else(|| p.prefer[0].to_string())
            } else {
                cfg.model.clone()
            };
            chat_once(&format!("{}/chat/completions", p.base), Some(&cfg.key), &model, &msgs, false).map(|r| (r, model))
        };
        let ms = t0.elapsed().as_millis();
        let text = match res {
            Ok((r, model)) => format!(
                "✓ Работает! {} ответила за {},{} с: «{}»",
                model,
                ms / 1000,
                (ms % 1000) / 100,
                r.replace('\n', " ").chars().take(90).collect::<String>()
            ),
            Err(e) => format!("✗ Не работает: {e}"),
        };
        if let Ok(mut t) = TEST.lock() {
            *t = text;
        }
        TESTING.store(false, Relaxed);
        notify();
    });
}

/// Загрузить список моделей провайдера (для выбора).
pub fn fetch_models(cfg: Cfg) {
    let _ = std::thread::Builder::new().name("ai-models".into()).spawn(move || {
        let pi = cfg.provider.min(PROVIDERS.len() - 1);
        let list = if pi == 0 {
            Ok(Vec::new())
        } else if cfg.key.trim().is_empty() {
            Err("нужен ключ".to_string())
        } else {
            list_models(&PROVIDERS[pi], &cfg.key)
        };
        match list {
            Ok(v) => {
                if let Ok(mut m) = MODELS.lock() {
                    *m = (pi, v);
                }
            }
            Err(e) => {
                if let Ok(mut t) = TEST.lock() {
                    *t = format!("✗ Список моделей: {e}");
                }
            }
        }
        notify();
    });
}

fn url_encode(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => o.push(b as char),
            _ => o.push_str(&format!("%{b:02X}")),
        }
    }
    o
}

/// Нарисовать картинку по описанию (бесплатно, Pollinations) и сохранить в %APPDATA%\AutoClicker.
/// Бесплатный сервер без ключа пускает примерно раз в 15 секунд и иногда занят — поэтому до 4 попыток.
fn draw_now(prompt: &str) -> Result<String, String> {
    let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() % 100000).unwrap_or(1);
    let enc = url_encode(prompt.trim());
    let tries = [
        (0u64, format!("https://image.pollinations.ai/prompt/{enc}?width=512&height=512&nologo=true&seed={seed}")),
        (6, format!("https://image.pollinations.ai/prompt/{enc}?width=512&height=512&model=flux&seed={seed}")),
        (16, format!("https://image.pollinations.ai/prompt/{enc}?width=512&height=512&model=turbo&seed={}", seed + 1)),
        (20, format!("https://image.pollinations.ai/prompt/{enc}")),
    ];
    let mut last = String::from("нет связи с сервером картинок");
    let mut got: Option<Vec<u8>> = None;
    for (wait, url) in tries {
        std::thread::sleep(std::time::Duration::from_secs(wait));
        match request("GET", &url, &[], None, 90000) {
            Some((200, bytes)) if bytes.len() >= 1000 && crate::rbxinfo::decode_image(&bytes).is_some() => {
                got = Some(bytes);
                break;
            }
            Some((200, _)) => last = "пришла не картинка".into(),
            Some((code, _)) => last = format!("сервер картинок занят ({code})"),
            None => {}
        }
    }
    let Some(bytes) = got else {
        return Err(format!("{last} — попробуй ещё раз через минуту"));
    };
    let dir = std::path::PathBuf::from(std::env::var_os("APPDATA").ok_or("нет APPDATA")?).join("AutoClicker");
    let _ = std::fs::create_dir_all(&dir);
    let ext = if bytes.starts_with(&[0x89, b'P']) { "png" } else { "jpg" };
    let path = dir.join(format!("ai-picture-{seed}.{ext}"));
    std::fs::write(&path, &bytes).map_err(|e| e.to_string())?;
    Ok(path.to_string_lossy().to_string())
}

pub fn draw(prompt: String) {
    push(Role::Note, "Рисую картинку… (обычно 10–40 секунд, если сервер занят — до пары минут)");
    let _ = std::thread::Builder::new().name("ai-draw".into()).spawn(move || {
        let r = draw_now(&prompt);
        if let Ok(mut d) = DRAWN.lock() {
            *d = Some(r);
        }
        notify();
    });
}

/// Вырезать [[apply:…]] и [[draw:…]] из ответа.
fn split_actions(t: &str) -> (String, Vec<String>) {
    let mut out = String::new();
    let mut acts = Vec::new();
    let mut rest = t;
    while let Some(i) = rest.find("[[") {
        out.push_str(&rest[..i]);
        let after = &rest[i + 2..];
        if let Some(j) = after.find("]]") {
            let raw = after[..j].trim();
            let cmd = raw.to_lowercase();
            if let Some(id) = cmd.strip_prefix("apply:") {
                let id = id.trim().to_string();
                if ACTION_LIST.iter().any(|(a, _)| *a == id) && !acts.contains(&id) {
                    acts.push(id);
                }
            } else if cmd.starts_with("montage:") {
                let p = raw[8..].trim();
                if !acts.iter().any(|a: &String| a.starts_with("montage:")) {
                    acts.push(format!("montage:{p}"));
                }
            } else if cmd.starts_with("draw:") {
                let p = raw[5..].trim();
                if !p.is_empty() && !acts.iter().any(|a: &String| a.starts_with("draw:")) {
                    acts.push(format!("draw:{p}"));
                }
            }
            rest = &after[j + 2..];
        } else {
            rest = after;
        }
    }
    out.push_str(rest);
    // убрать markdown-звёздочки и лишние пустые строки
    let out = out.replace("**", "").replace("### ", "").replace("## ", "").replace("`", "");
    let mut clean = String::new();
    let mut blank = false;
    for l in out.lines().map(|l| l.trim_end()) {
        if l.trim().is_empty() {
            if !blank && !clean.is_empty() {
                clean.push('\n');
            }
            blank = true;
        } else {
            if !clean.is_empty() && !clean.ends_with('\n') {
                clean.push('\n');
            }
            clean.push_str(l);
            blank = false;
        }
    }
    (clean.trim().to_string(), acts)
}

/// Проверка в CI: `AutoClicker.exe --ai-test out.txt` — вопрос без ключа + картинка.
pub fn self_test(out: &str) {
    let ctx = "Процессор: тестовый, 4 потока; память 16 ГБ; игра не запущена.";
    let cfg = Cfg::default();
    let r = answer(&cfg, ctx, &[], "Нарисуй мне прицел в виде черепа и включи прицел. Одним предложением.");
    let mut text = match r {
        Ok((t, m)) => {
            let (c, a) = split_actions(&t);
            format!("OK [{m}] actions={a:?} :: {}", c.replace('\n', " "))
        }
        Err(e) => format!("FAIL :: {e}"),
    };
    text += &match draw_now("glowing red skull crosshair, centered, isolated on plain black background") {
        Ok(p) => format!(" || DRAW OK {} байт", std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0)),
        Err(e) => format!(" || DRAW FAIL {e}"),
    };
    let _ = std::fs::write(out, text);
}
