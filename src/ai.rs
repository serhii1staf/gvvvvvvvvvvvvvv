//! Настоящий ИИ-помощник: большая языковая модель через бесплатные API
//! (Groq, Google Gemini, OpenRouter, Cerebras — по ключу; без ключа — пробуем открытый Pollinations).
//! ИИ видит только характеристики ПК, нагрузку и настройки программы — больше ничего не отправляем.
//! Он может включать функции программы командами [[apply:…]] — только из безопасного списка.

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::Relaxed};
use std::sync::Mutex;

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

pub static CHAT: Mutex<Vec<Msg>> = Mutex::new(Vec::new());
/// Команды, которые ИИ попросил выполнить (забирает окно).
pub static ACTIONS: Mutex<Vec<String>> = Mutex::new(Vec::new());
pub static BUSY: AtomicBool = AtomicBool::new(false);
/// Какая модель ответила последней — для подписи в окне.
pub static MODEL: Mutex<String> = Mutex::new(String::new());
static HWND: AtomicIsize = AtomicIsize::new(0);
/// Выбранная модель у провайдера с ключом (чтобы не спрашивать список каждый раз).
static CHOSEN: Mutex<Option<(String, String)>> = Mutex::new(None);

/// Безопасные действия, которые ИИ может включить сам. (id, что делает)
pub const ACTION_LIST: [(&str, &str); 9] = [
    ("smart", "подобрать всё под этот ПК: графика Roblox + всё ускорение Windows"),
    ("maxfps", "графика Roblox «Максимум FPS» (самая лёгкая)"),
    ("fpscap", "снять лимит 60 FPS в Roblox (ставит лимит под частоту экрана, минимум 144)"),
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
                text: "Привет! Я ИИ-помощник — настоящая языковая модель. Вижу характеристики твоего ПК, нагрузку \
                       и настройки программы. Спроси что угодно: как поднять FPS, почему шумят кулеры, что \
                       тормозит. Могу сам включить нужные функции программы (только безопасные)."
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

/// Похоже на ключ API? (тогда текст из поля ввода не отправляем в чат, а сохраняем как ключ)
pub fn looks_like_key(s: &str) -> bool {
    let s = s.trim();
    !s.contains(' ')
        && s.len() >= 20
        && (s.starts_with("gsk_") || s.starts_with("AIza") || s.starts_with("sk-or-") || s.starts_with("csk-") || s.starts_with("sk_"))
}

pub fn provider_name(key: &str) -> &'static str {
    let k = key.trim();
    if k.is_empty() {
        "без ключа"
    } else if k.starts_with("gsk_") {
        "Groq"
    } else if k.starts_with("AIza") {
        "Google Gemini"
    } else if k.starts_with("sk-or-") {
        "OpenRouter"
    } else if k.starts_with("csk-") {
        "Cerebras"
    } else if k.starts_with("sk_") {
        "Pollinations"
    } else {
        "свой ключ"
    }
}

/// (адрес API, предпочитаемые модели по порядку)
fn base_of(key: &str) -> (&'static str, &'static [&'static str]) {
    let k = key.trim();
    if k.starts_with("gsk_") {
        (
            "https://api.groq.com/openai/v1",
            &["llama-3.3-70b-versatile", "openai/gpt-oss-120b", "moonshotai/kimi-k2", "qwen", "llama-3.1-8b-instant"],
        )
    } else if k.starts_with("AIza") {
        (
            "https://generativelanguage.googleapis.com/v1beta/openai",
            &["gemini-flash-latest", "gemini-2.5-flash", "gemini-2.0-flash", "flash"],
        )
    } else if k.starts_with("csk-") {
        ("https://api.cerebras.ai/v1", &["llama-3.3-70b", "gpt-oss-120b", "qwen", "llama"])
    } else if k.starts_with("sk_") {
        ("https://gen.pollinations.ai/v1", &["openai", "mistral", "gemini"])
    } else {
        (
            "https://openrouter.ai/api/v1",
            &["llama-3.3-70b-instruct:free", "deepseek-chat-v3", "gemini-2.0-flash-exp:free", "qwen", ":free"],
        )
    }
}

/// Список моделей провайдера → лучшая из подходящих.
fn choose_model(base: &str, key: &str, prefer: &[&str]) -> Option<String> {
    if let Ok(c) = CHOSEN.lock() {
        if let Some((b, m)) = c.as_ref() {
            if b == base {
                return Some(m.clone());
            }
        }
    }
    let auth = vec![format!("Authorization: Bearer {}", key.trim())];
    let (code, body) = request("GET", &format!("{base}/models"), &auth, None, 15000)?;
    if code != 200 {
        return None;
    }
    let j: serde_json::Value = serde_json::from_slice(&body).ok()?;
    let ids: Vec<String> = j
        .get("data")?
        .as_array()?
        .iter()
        .filter_map(|m| m.get("id")?.as_str().map(|s| s.trim_start_matches("models/").to_string()))
        .filter(|id| {
            let l = id.to_lowercase();
            !["whisper", "tts", "guard", "embed", "image", "vision", "audio", "live", "veo", "imagen", "orpheus", "safety"]
                .iter()
                .any(|b| l.contains(b))
        })
        .collect();
    let free_only = base.contains("openrouter");
    let pick = prefer
        .iter()
        .find_map(|p| ids.iter().find(|id| id.contains(p) && (!free_only || id.ends_with(":free"))))
        .or_else(|| ids.iter().find(|id| !free_only || id.ends_with(":free")))?
        .clone();
    if let Ok(mut c) = CHOSEN.lock() {
        *c = Some((base.to_string(), pick.clone()));
    }
    Some(pick)
}

fn chat_once(url: &str, key: Option<&str>, model: &str, msgs: &serde_json::Value) -> Result<String, String> {
    let mut h = Vec::new();
    if let Some(k) = key {
        h.push(format!("Authorization: Bearer {}", k.trim()));
    }
    let mut body = serde_json::json!({
        "messages": msgs,
        "temperature": 0.6,
        "max_tokens": 700,
    });
    if !model.is_empty() {
        body["model"] = serde_json::Value::String(model.to_string());
    }
    let Some((code, resp)) = post_json(url, &h, &body, 60000) else {
        return Err("нет связи с сервером ИИ (проверь интернет)".into());
    };
    let j: serde_json::Value = serde_json::from_slice(&resp).unwrap_or(serde_json::Value::Null);
    if code == 200 {
        if let Some(t) = j.pointer("/choices/0/message/content").and_then(|v| v.as_str()) {
            let t = t.trim();
            if !t.is_empty() {
                return Ok(t.to_string());
            }
        }
        return Err("ИИ прислал пустой ответ".into());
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
        429 => "слишком много вопросов подряд — бесплатный лимит, подожди минуту".into(),
        _ => format!("ошибка {code}. {msg}"),
    })
}

/// Задать вопрос (в отдельном потоке). `context` — данные о ПК и программе.
pub fn ask(key: String, context: String, question: String) {
    if BUSY.swap(true, Relaxed) {
        return;
    }
    let history: Vec<Msg> = CHAT.lock().map(|c| c.clone()).unwrap_or_default();
    push(Role::User, question.clone());
    let _ = std::thread::Builder::new().name("ai".into()).spawn(move || {
        let res = answer(&key, &context, &history, &question);
        match res {
            Ok((text, model)) => {
                let (clean, acts) = split_actions(&text);
                if let Ok(mut m) = MODEL.lock() {
                    *m = model;
                }
                push(Role::Ai, clean);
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

fn system_prompt(context: &str) -> String {
    let acts: String = ACTION_LIST.iter().map(|(id, d)| format!("- [[apply:{id}]] — {d}\n")).collect();
    format!(
        "Ты — ИИ-помощник внутри программы «Автокликер» для Windows (автокликер, зум, свой прицел, ускорение FPS, \
         настройки графики Roblox через официальный список разрешённых флагов). Пользователь — школьник/геймер, \
         пишет по-русски. Отвечай по-русски, на «ты», дружелюбно и коротко: 2–7 предложений или короткий список. \
         Без markdown-заголовков и таблиц.\n\
         ГЛАВНОЕ ПРАВИЛО — ничего не сломать: никогда не советуй читы, инжекторы, эксплойты, FPS-анлокеры с \
         записью в память, правку файлов игр, разгон процессора/видеокарты, ручную правку реестра, отключение \
         антивируса или обновлений Windows, «чистилки» и сомнительные программы. За такое банят или ломается ПК. \
         Скины на оружие и подмена текстур в чужих играх — нельзя (бан). Список игроков сервера с никами и \
         статистикой Roblox не даёт — честно говори это.\n\
         Шум кулеров при игре — это нормально: процессор и видеокарта работают на полную, у них есть защита от \
         перегрева. Если мешает — предложи тихий режим.\n\
         Ты можешь сам включить функции программы: добавь в конце ответа команду (одну или несколько) из списка, \
         программа выполнит их сама. Используй, только если это реально поможет по вопросу:\n{acts}\
         Данные прямо сейчас (из программы):\n{context}"
    )
}

fn answer(key: &str, context: &str, history: &[Msg], q: &str) -> Result<(String, String), String> {
    let mut msgs = vec![serde_json::json!({"role": "system", "content": system_prompt(context)})];
    // последние реплики — чтобы ИИ помнил разговор
    let tail: Vec<&Msg> = history.iter().filter(|m| m.role != Role::Note).collect();
    for m in tail.iter().skip(tail.len().saturating_sub(10)) {
        let role = if m.role == Role::User { "user" } else { "assistant" };
        msgs.push(serde_json::json!({"role": role, "content": m.text}));
    }
    msgs.push(serde_json::json!({"role": "user", "content": q}));
    let msgs = serde_json::Value::Array(msgs);

    let key = key.trim();
    if !key.is_empty() {
        let (base, prefer) = base_of(key);
        let model = choose_model(base, key, prefer).unwrap_or_else(|| prefer[0].to_string());
        let r = chat_once(&format!("{base}/chat/completions"), Some(key), &model, &msgs);
        if r.is_err() {
            // модель могли убрать — в следующий раз выберем заново
            if let Ok(mut c) = CHOSEN.lock() {
                *c = None;
            }
        }
        return r.map(|t| (t, format!("{} · {}", provider_name(key), model)));
    }
    // без ключа: открытые бесплатные серверы (могут не работать — тогда просим ключ)
    let mut last = String::new();
    for (url, model, name) in [
        ("https://text.pollinations.ai/openai", "openai", "Pollinations (без ключа)"),
        ("https://ai.hackclub.com/chat/completions", "", "Hack Club AI (без ключа)"),
    ] {
        match chat_once(url, None, model, &msgs) {
            Ok(t) => return Ok((t, name.to_string())),
            Err(e) => last = e,
        }
    }
    Err(format!(
        "Бесплатные серверы без ключа сейчас не отвечают ({last}). Возьми бесплатный ключ — кнопка «Получить \
         бесплатный ключ» ниже (Groq, вход через Google, 1 минута), вставь его в поле и нажми «Отправить»."
    ))
}

/// Вырезать [[apply:…]] из ответа.
fn split_actions(t: &str) -> (String, Vec<String>) {
    let mut out = String::new();
    let mut acts = Vec::new();
    let mut rest = t;
    while let Some(i) = rest.find("[[") {
        out.push_str(&rest[..i]);
        let after = &rest[i + 2..];
        if let Some(j) = after.find("]]") {
            let cmd = after[..j].trim().to_lowercase();
            if let Some(id) = cmd.strip_prefix("apply:") {
                let id = id.trim().to_string();
                if ACTION_LIST.iter().any(|(a, _)| *a == id) && !acts.contains(&id) {
                    acts.push(id);
                }
            }
            rest = &after[j + 2..];
        } else {
            rest = after;
        }
    }
    out.push_str(rest);
    // убрать markdown-звёздочки и лишние пустые строки
    let out = out.replace("**", "").replace("### ", "").replace("## ", "");
    let lines: Vec<&str> = out.lines().map(|l| l.trim_end()).collect();
    let mut clean = String::new();
    let mut blank = false;
    for l in lines {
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

/// Проверка в CI: `AutoClicker.exe --ai-test out.txt` — задаёт вопрос без ключа и пишет результат.
pub fn self_test(out: &str) {
    let key = std::env::var("AC_AI_KEY").unwrap_or_default();
    let ctx = "Процессор: тестовый, 4 потока; память 16 ГБ; игра не запущена.";
    let r = answer(&key, ctx, &[], "Скажи одним предложением, что ты умеешь. Включи прицел.");
    let text = match r {
        Ok((t, m)) => {
            let (c, a) = split_actions(&t);
            format!("OK [{m}] actions={a:?} :: {}", c.replace('\n', " "))
        }
        Err(e) => format!("FAIL :: {e}"),
    };
    let _ = std::fs::write(out, text);
}
