//! GitHub для ИИ-помощника: справка о репозитории, список файлов, чтение файла, issues и PR.
//! ИИ пишет команду [[gh:…]] — программа её выполняет и отдаёт результат; сам токен ему не выдаём.
//! Токен (classic PAT, scope public_repo / repo) лежит только на этом ПК в настройках.
//! Без токена — тоже работает, но GitHub даёт лишь 60 запросов в час и только публичные данные.

use crate::net::request;

const UA: &str = "User-Agent: AutoClicker";

fn enc(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => o.push(b as char),
            _ => o.push_str(&format!("%{b:02X}")),
        }
    }
    o
}

fn parse_repo(s: &str) -> Result<(String, String), String> {
    let s = s.trim().trim_matches('`').trim();
    let s = s
        .strip_prefix("https://github.com/")
        .or_else(|| s.strip_prefix("http://github.com/"))
        .or_else(|| s.strip_prefix("github.com/"))
        .unwrap_or(s)
        .trim_matches('/');
    let (o, r) = s
        .split_once('/')
        .ok_or_else(|| "нужен вид «владелец/репозиторий», например serhii1staf/gvvvvvvvvvvvvvv".to_string())?;
    let clean = |x: &str| x.chars().filter(|c| !c.is_control()).take(100).collect::<String>();
    let r = clean(r).trim_end_matches(".git").to_string();
    if o.is_empty() || r.is_empty() {
        return Err("нужен вид «владелец/репозиторий»".into());
    }
    Ok((clean(o), r))
}

/// GitHub API → разобранный JSON (или человеческая ошибка).
fn gh(path: &str, token: &str) -> Result<serde_json::Value, String> {
    let url = format!("https://api.github.com{path}");
    let mut h = vec![
        UA.to_string(),
        "Accept: application/vnd.github+json".to_string(),
        "X-GitHub-Api-Version: 2022-11-28".to_string(),
    ];
    if !token.trim().is_empty() {
        h.push(format!("Authorization: Bearer {}", token.trim()));
    }
    match request("GET", &url, &h, None, 20_000) {
        Some((200, body)) => serde_json::from_slice(&body).map_err(|_| "не смог разобрать ответ GitHub".to_string()),
        Some((401, _)) => Err("токен GitHub не подошёл (401) — проверь его в настройках ИИ".into()),
        Some((403, body)) => {
            let msg = serde_json::from_slice::<serde_json::Value>(&body)
                .ok()
                .and_then(|j| j.get("message").and_then(|v| v.as_str()).map(|s| s.to_string()))
                .unwrap_or_else(|| "возможно, кончился лимит запросов".into());
            Err(format!("GitHub отказал (403): {msg}"))
        }
        Some((404, _)) => Err("такого репозитория/файла нет (404) — или он приватный, а токена нет".into()),
        Some((code, body)) => {
            let msg = serde_json::from_slice::<serde_json::Value>(&body)
                .ok()
                .and_then(|j| j.get("message").and_then(|v| v.as_str()).map(|s| s.to_string()))
                .unwrap_or_default();
            Err(format!("GitHub ответил {code}. {msg}"))
        }
        None => Err("нет связи с api.github.com (проверь интернет)".into()),
    }
}

/// base64 (стандартный алфавит GitHub) → байты. Самодостаточно, без библиотек.
fn b64decode(s: &str) -> Result<Vec<u8>, String> {
    fn val(c: u8) -> Option<u32> {
        match c {
            b'A'..=b'Z' => Some((c - b'A') as u32),
            b'a'..=b'z' => Some((c - b'a' + 26) as u32),
            b'0'..=b'9' => Some((c - b'0' + 52) as u32),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let mut acc: u32 = 0;
    let mut nbits: u32 = 0;
    for b in s.bytes() {
        if b == b'=' || b == b'\n' || b == b'\r' || b == b' ' || b == b'\t' {
            continue;
        }
        let Some(v) = val(b) else { return Err("содержимое файла не в base64".into()) };
        acc = (acc << 6) | v;
        nbits += 6;
        if nbits >= 8 {
            nbits -= 8;
            out.push(((acc >> nbits) & 0xFF) as u8);
            acc &= (1u32 << nbits) - 1;
        }
    }
    Ok(out)
}

fn cap(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let t: String = s.chars().take(max).collect();
    format!("{t}\n… (обрезано)")
}

fn repo_info(repo: &str, token: &str) -> (String, String) {
    let short: String = repo.chars().take(80).collect();
    let (o, r) = match parse_repo(repo) {
        Ok(v) => v,
        Err(e) => return (format!("🐙 {e}"), format!("GitHub: {e}")),
    };
    match gh(&format!("/repos/{o}/{r}"), token) {
        Ok(j) => {
            let desc = j.get("description").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).unwrap_or("—");
            let lang = j.get("language").and_then(|v| v.as_str()).unwrap_or("—");
            let stars = j.get("stargazers_count").and_then(|v| v.as_u64()).unwrap_or(0);
            let forks = j.get("forks_count").and_then(|v| v.as_u64()).unwrap_or(0);
            let issues = j.get("open_issues_count").and_then(|v| v.as_u64()).unwrap_or(0);
            let branch = j.get("default_branch").and_then(|v| v.as_str()).unwrap_or("main").to_string();
            let pushed = j.get("pushed_at").and_then(|v| v.as_str()).unwrap_or("").chars().take(10).collect::<String>();
            let private = j.get("private").and_then(|v| v.as_bool()).unwrap_or(false);
            let lic = j.get("license").and_then(|v| v.get("spdx_id")).and_then(|v| v.as_str()).unwrap_or("—");
            let note = format!("🐙 Смотрю {o}/{r}…");
            let res = format!(
                "Репозиторий {o}/{r} ({vis}): {desc}\nЯзык: {lang} · ★ {stars} · форков {forks} · открытых issues/PR: {issues} · ветка по умолчанию: {branch} · лицензия: {lic} · последний пуш: {pushed}\nhttps://github.com/{o}/{r}",
                vis = if private { "приватный" } else { "публичный" }
            );
            (note, res)
        }
        Err(e) => (format!("🐙 Не открылся {short}: {e}"), format!("Не вышло посмотреть {o}/{r}: {e}")),
    }
}

fn tree(repo: &str, branch: Option<&str>, token: &str) -> (String, String) {
    let short: String = repo.chars().take(80).collect();
    let (o, r) = match parse_repo(repo) {
        Ok(v) => v,
        Err(e) => return (format!("🐙 {e}"), format!("GitHub: {e}")),
    };
    // без указанной ветки — ветка по умолчанию
    let br = match branch {
        Some(b) if !b.trim().is_empty() => b.trim().to_string(),
        _ => gh(&format!("/repos/{o}/{r}"), token)
            .ok()
            .and_then(|j| j.get("default_branch").and_then(|v| v.as_str()).map(|s| s.to_string()))
            .unwrap_or_else(|| "main".to_string()),
    };
    match gh(&format!("/repos/{o}/{r}/git/trees/{}?recursive=1", enc(&br)), token) {
        Ok(j) => {
            let truncated = j.get("truncated").and_then(|v| v.as_bool()).unwrap_or(false);
            let paths: Vec<String> = j
                .get("tree")
                .and_then(|t| t.as_array())
                .map(|a| {
                    a.iter()
                        .filter(|it| it.get("type").and_then(|t| t.as_str()) == Some("blob"))
                        .filter_map(|it| it.get("path").and_then(|p| p.as_str()).map(|s| s.to_string()))
                        .take(300)
                        .collect()
                })
                .unwrap_or_default();
            let note = format!("🐙 Смотрю файлы {o}/{r}…");
            let mut res = format!("Файлы репозитория {o}/{r} (ветка {br}), {} шт.{}\n", paths.len(), if truncated { " (список урезан GitHub)" } else { "" });
            res += &paths.join("\n");
            (note, cap(&res, 14000))
        }
        Err(e) => (format!("🐙 Не открылся {short}: {e}"), format!("Не вышло посмотреть дерево {o}/{r}: {e}")),
    }
}

fn read_file(repo: &str, path: &str, token: &str) -> (String, String) {
    let short: String = path.chars().take(80).collect();
    let (o, r) = match parse_repo(repo) {
        Ok(v) => v,
        Err(e) => return (format!("🐙 {e}"), format!("GitHub: {e}")),
    };
    let path = path.trim().trim_start_matches('/');
    if path.is_empty() || path.contains("..") {
        return ("🐙 Не понял путь".to_string(), "GitHub: нужен путь внутри репозитория, например src/main.rs".to_string());
    }
    let enc_path = path.split('/').map(enc).collect::<Vec<_>>().join("/");
    match gh(&format!("/repos/{o}/{r}/contents/{enc_path}"), token) {
        Ok(j) => {
            if let Some(arr) = j.as_array() {
                // это директория — перечисляем содержимое
                let mut res = format!("Папка {path} в {o}/{r}:\n");
                for it in arr.iter().take(120) {
                    let n = it.get("name").and_then(|v| v.as_str()).unwrap_or("?");
                    let t = it.get("type").and_then(|v| v.as_str()).unwrap_or("");
                    res += &format!("{} {n}\n", if t == "dir" { "📁" } else { "📄" });
                }
                return (format!("🐙 Смотрю папку {short}…"), cap(&res, 8000));
            }
            let size = j.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
            if size > 300_000 {
                return (
                    format!("🐙 Файл {short} слишком большой"),
                    format!("Файл {path} слишком большой ({size} байт) — попроси ИИ посмотреть конкретные строки или другой файл."),
                );
            }
            let b64 = j.get("content").and_then(|v| v.as_str()).unwrap_or("");
            match b64decode(b64) {
                Ok(bytes) => {
                    let text = String::from_utf8_lossy(&bytes).into_owned();
                    (format!("🐙 Читаю {short}…"), cap(&format!("Файл {o}/{r}:{path}:\n{text}"), 14000))
                }
                Err(e) => (format!("🐙 Не открылся {short}: {e}"), format!("Не вышло прочитать {path}: {e}")),
            }
        }
        Err(e) => (format!("🐙 Не открылся {short}: {e}"), format!("Не вышло прочитать {path} в {o}/{r}: {e}")),
    }
}

fn issues(repo: &str, token: &str) -> (String, String) {
    let (o, r) = match parse_repo(repo) {
        Ok(v) => v,
        Err(e) => return (format!("🐙 {e}"), format!("GitHub: {e}")),
    };
    match gh(&format!("/repos/{o}/{r}/issues?state=open&per_page=30"), token) {
        Ok(j) => {
            let mut out = Vec::new();
            if let Some(a) = j.as_array() {
                for it in a {
                    // issues с ключом pull_request — это PR, не issues
                    if it.get("pull_request").is_some() {
                        continue;
                    }
                    let n = it.get("number").and_then(|v| v.as_u64()).unwrap_or(0);
                    let t = it.get("title").and_then(|v| v.as_str()).unwrap_or("");
                    let u = it.get("user").and_then(|v| v.get("login")).and_then(|v| v.as_str()).unwrap_or("?");
                    out.push(format!("#{n} {t} — @{u}"));
                    if out.len() >= 15 {
                        break;
                    }
                }
            }
            let res = if out.is_empty() {
                format!("В {o}/{r} нет открытых issues.")
            } else {
                format!("Открытые issues в {o}/{r} ({} шт.):\n{}", out.len(), out.join("\n"))
            };
            (format!("🐙 Смотрю issues {o}/{r}…"), cap(&res, 8000))
        }
        Err(e) => (format!("🐙 {e}"), format!("Не вышло посмотреть issues в {o}/{r}: {e}")),
    }
}

fn prs(repo: &str, token: &str) -> (String, String) {
    let (o, r) = match parse_repo(repo) {
        Ok(v) => v,
        Err(e) => return (format!("🐙 {e}"), format!("GitHub: {e}")),
    };
    match gh(&format!("/repos/{o}/{r}/pulls?state=open&per_page=15"), token) {
        Ok(j) => {
            let mut out = Vec::new();
            if let Some(a) = j.as_array() {
                for it in a.iter().take(15) {
                    let n = it.get("number").and_then(|v| v.as_u64()).unwrap_or(0);
                    let t = it.get("title").and_then(|v| v.as_str()).unwrap_or("");
                    let u = it.get("user").and_then(|v| v.get("login")).and_then(|v| v.as_str()).unwrap_or("?");
                    let from = it.get("head").and_then(|v| v.get("ref")).and_then(|v| v.as_str()).unwrap_or("?");
                    let to = it.get("base").and_then(|v| v.get("ref")).and_then(|v| v.as_str()).unwrap_or("?");
                    out.push(format!("#{n} {t} — @{u} ({from} → {to})"));
                }
            }
            let res = if out.is_empty() {
                format!("В {o}/{r} нет открытых PR.")
            } else {
                format!("Открытые PR в {o}/{r} ({} шт.):\n{}", out.len(), out.join("\n"))
            };
            (format!("🐙 Смотрю PR {o}/{r}…"), cap(&res, 8000))
        }
        Err(e) => (format!("🐙 {e}"), format!("Не вышло посмотреть PR в {o}/{r}: {e}")),
    }
}

/// Выполнить команду [[gh:…]] — вернуть (заметка в чат, результат для модели).
pub fn run(cmd: &str, token: &str) -> (String, String) {
    let rest = cmd.strip_prefix("gh:").unwrap_or(cmd).trim();
    let mut it = rest.splitn(2, ' ');
    let what = it.next().unwrap_or("").to_lowercase();
    let args = it.next().unwrap_or("").trim();
    match what.as_str() {
        "repo" => repo_info(args, token),
        "tree" => {
            let mut p = args.splitn(2, ' ');
            let repo = p.next().unwrap_or("").to_string();
            let branch = p.next().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
            tree(&repo, branch.as_deref(), token)
        }
        "read" => {
            let (repo, path) = match args.split_once(' ') {
                Some((r, p)) => (r.trim().to_string(), p.trim().trim_matches('`').to_string()),
                None => return ("🐙 Не понял путь".to_string(), "GitHub: нужен вид [[gh:read owner/repo путь]], например [[gh:read serhii1staf/gvvvvvvvvvvvvvv src/main.rs]]".to_string()),
            };
            read_file(&repo, &path, token)
        }
        "issues" => issues(args, token),
        "prs" | "pulls" => prs(args, token),
        _ => (
            format!("🐙 Не понял команду «{rest}»"),
            "GitHub: команды — [[gh:repo owner/name]], [[gh:tree owner/name]], [[gh:read owner/name путь]], [[gh:issues owner/name]], [[gh:prs owner/name]]".to_string(),
        ),
    }
}
