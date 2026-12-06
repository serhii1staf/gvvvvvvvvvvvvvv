//! Профиль Roblox и игра, в которую сейчас играешь.
//! Откуда берём: из логов Roblox (%LOCALAPPDATA%\Roblox\logs — Roblox сам пишет их на диск,
//! так же их читает Bloxstrap), а имя, аватарку и название игры — с открытых API roblox.com.
//! В сам Roblox ничего не лезем — бана быть не может.

use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::atomic::{AtomicIsize, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::gfx::Img;
use crate::net::{get, get_json};

pub const WM_APP_RBXINFO: u32 = 0x8000 + 21;

#[derive(Clone, Default)]
pub struct Info {
    pub user_id: u64,
    pub user_name: String,
    pub display: String,
    pub avatar: Option<Img>,
    pub in_game: bool,
    pub place_id: u64,
    pub universe_id: u64,
    pub job_id: String,
    pub game_name: String,
    pub creator: String,
    pub playing: u64,
    pub visits: u64,
    pub icon: Option<Img>,
    // ---- подробно (страница внутри приложения) ----
    pub about: String,
    pub joined: String,
    pub friends: u64,
    pub followers: u64,
    pub following: u64,
    pub avatar_full: Option<Img>,
    pub game_about: String,
    pub max_players: u64,
    pub favorites: u64,
    pub up_votes: u64,
    pub down_votes: u64,
    pub updated: String,
    pub genre: String,
    pub thumb: Option<Img>,
    // ---- сервер ----
    /// какой лог читаем (для проверки) и запущен ли Roblox
    pub log_file: String,
    pub joined_at: String,
    pub server_ip: String,
    pub server_loc: String,
    pub server_ping: u32,
    pub server_fps: f32,
    pub server_players: u64,
    pub server_max: u64,
    /// 0 — нет данных, 1 — ищу, 2 — нашёл, 3 — не нашёл в открытом списке
    pub server_state: u8,
    pub faces: Vec<Img>,
    // ---- проверка «ещё в игре?» (Roblox при выходе в меню может ничего не писать в лог) ----
    /// сколько секунд лог не менялся
    pub log_idle: u64,
    /// присутствие по API Roblox: -1 — не знаю, 0 — не в сети, 1 — в приложении, 2 — в игре, 3 — Studio
    pub presence: i8,
    /// показывает ли API «в игре» для этого аккаунта (проверяем сразу после входа): -1 — не знаю
    pub presence_ok: i8,
    /// решили, что игрок уже вышел, хотя строки выхода в логе нет
    pub left_quiet: bool,
    /// свой настоящий пинг до сервера (ICMP, раз в 5 с); 0 — сервер не отвечает на ping
    pub my_ping: u32,
    /// когда последний раз обновили данные сервера из списка Roblox
    pub server_at: Option<Instant>,
}

/// Код страны → по-русски (самые частые места серверов Roblox).
fn country_ru(c: &str) -> String {
    match c {
        "DE" => "Германия",
        "NL" => "Нидерланды",
        "FR" => "Франция",
        "GB" => "Великобритания",
        "PL" => "Польша",
        "US" => "США",
        "CA" => "Канада",
        "SG" => "Сингапур",
        "JP" => "Япония",
        "IN" => "Индия",
        "AU" => "Австралия",
        "BR" => "Бразилия",
        "HK" => "Гонконг",
        "SE" => "Швеция",
        "NO" => "Норвегия",
        "FI" => "Финляндия",
        "ES" => "Испания",
        "IT" => "Италия",
        "UA" => "Украина",
        "RU" => "Россия",
        "TR" => "Турция",
        "KR" => "Корея",
        "MX" => "Мексика",
        "ZA" => "ЮАР",
        "AE" => "ОАЭ",
        _ => c,
    }
    .to_string()
}

/// Город сервера по IP (ipinfo.io — бесплатно, без ключа; так же делает Bloxstrap).
fn locate(ip: &str) -> String {
    let Some(j) = get_json(&format!("https://ipinfo.io/{ip}/json")) else { return String::new() };
    let city = j.get("city").and_then(|v| v.as_str()).unwrap_or("");
    let country = country_ru(j.get("country").and_then(|v| v.as_str()).unwrap_or(""));
    match (city.is_empty(), country.is_empty()) {
        (false, false) => format!("{city}, {country}"),
        (true, false) => country,
        (false, true) => city.to_string(),
        _ => String::new(),
    }
}

/// Ищем свой сервер в открытом списке серверов игры (по jobId): пинг, FPS сервера, игроки, аватарки.
/// Ники и профили других игроков Roblox в этом списке не отдаёт — только картинки-аватарки.
fn fetch_server(info: &mut Info, place: u64, job: &str) -> bool {
    let mut cursor = String::new();
    for _page in 0..12 {
        let url = format!(
            "https://games.roblox.com/v1/games/{place}/servers/Public?limit=100&excludeFullGames=false{}",
            if cursor.is_empty() { String::new() } else { format!("&cursor={cursor}") }
        );
        let Some(j) = get_json(&url) else { return false };
        if let Some(list) = j.get("data").and_then(|d| d.as_array()) {
            if let Some(sv) = list.iter().find(|sv| sv.get("id").and_then(|v| v.as_str()) == Some(job)) {
                info.server_ping = sv.get("ping").and_then(|v| v.as_f64()).unwrap_or(0.0) as u32;
                info.server_fps = sv.get("fps").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                info.server_players = sv.get("playing").and_then(|v| v.as_u64()).unwrap_or(0);
                info.server_max = sv.get("maxPlayers").and_then(|v| v.as_u64()).unwrap_or(0);
                let tokens: Vec<String> = sv
                    .get("playerTokens")
                    .and_then(|t| t.as_array())
                    .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).take(24).collect())
                    .unwrap_or_default();
                info.faces = faces(&tokens);
                return true;
            }
        }
        match j.get("nextPageCursor").and_then(|v| v.as_str()) {
            Some(c) if !c.is_empty() => cursor = c.to_string(),
            _ => break,
        }
    }
    false
}

/// Присутствие игрока по открытому API Roblox (как в списке друзей):
/// 0 — не в сети, 1 — в приложении/на сайте, 2 — в игре, 3 — в Studio.
fn presence(user: u64) -> Option<u64> {
    let body = serde_json::json!({ "userIds": [user] });
    let (code, b) = crate::net::post_json("https://presence.roblox.com/v1/presence/users", &[], &body, 8000)?;
    if code != 200 {
        return None;
    }
    let j: serde_json::Value = serde_json::from_slice(&b).ok()?;
    j.pointer("/userPresences/0/userPresenceType")?.as_u64()
}

#[link(name = "iphlpapi")]
extern "system" {
    fn IcmpCreateFile() -> isize;
    fn IcmpSendEcho(h: isize, dst: u32, data: *const u8, size: u16, opts: *const u8, reply: *mut u8, reply_size: u32, timeout: u32) -> u32;
    fn IcmpCloseHandle(h: isize) -> i32;
}

/// Пинг до адреса (как команда ping): время ответа в мс или None, если не отвечает.
fn icmp_ping(ip: &str) -> Option<u32> {
    let o: Vec<u8> = ip.split('.').filter_map(|x| x.parse().ok()).collect();
    if o.len() != 4 {
        return None;
    }
    // IPAddr — байты адреса по порядку (сетевой порядок)
    let addr = u32::from_ne_bytes([o[0], o[1], o[2], o[3]]);
    unsafe {
        let h = IcmpCreateFile();
        if h == 0 || h == -1 {
            return None;
        }
        let data = [0x61u8; 32];
        let mut reply = [0u64; 32]; // ICMP_ECHO_REPLY + данные, выровнено
        let n = IcmpSendEcho(h, addr, data.as_ptr(), data.len() as u16, std::ptr::null(), reply.as_mut_ptr() as *mut u8, 256, 1000);
        IcmpCloseHandle(h);
        if n == 0 {
            return None;
        }
        let b = std::slice::from_raw_parts(reply.as_ptr() as *const u8, 16);
        let status = u32::from_le_bytes([b[4], b[5], b[6], b[7]]);
        let rtt = u32::from_le_bytes([b[8], b[9], b[10], b[11]]);
        (status == 0).then_some(rtt.max(1))
    }
}

/// Лог молчит дольше этого — проверяем по API Roblox, не вышел ли игрок в меню.
const QUIET_SECS: u64 = 150;

/// Аватарки игроков сервера по токенам (thumbnails batch).
fn faces(tokens: &[String]) -> Vec<Img> {
    if tokens.is_empty() {
        return Vec::new();
    }
    let req: Vec<serde_json::Value> = tokens
        .iter()
        .enumerate()
        .map(|(i, t)| {
            serde_json::json!({
                "requestId": format!("{i}"),
                "token": t,
                "type": "AvatarHeadShot",
                "size": "48x48",
                "format": "png",
                "isCircular": false
            })
        })
        .collect();
    let Some((200, body)) = crate::net::post_json("https://thumbnails.roblox.com/v1/batch", &[], &serde_json::Value::Array(req), 10000)
    else {
        return Vec::new();
    };
    let Ok(j) = serde_json::from_slice::<serde_json::Value>(&body) else { return Vec::new() };
    let mut out = Vec::new();
    if let Some(list) = j.get("data").and_then(|d| d.as_array()) {
        for d in list {
            if d.get("state").and_then(|v| v.as_str()) != Some("Completed") {
                continue;
            }
            if let Some(img) = d.get("imageUrl").and_then(|v| v.as_str()).and_then(get).and_then(|b| decode_image(&b)) {
                out.push(img);
            }
        }
    }
    out
}

/// "2006-02-27T21:06:40.3Z" → "27.02.2006"
fn date_ru(iso: &str) -> String {
    let d: Vec<&str> = iso.get(..10).unwrap_or("").split('-').collect();
    if d.len() == 3 {
        format!("{}.{}.{}", d[2], d[1], d[0])
    } else {
        String::new()
    }
}

fn count(url: &str) -> u64 {
    get_json(url).and_then(|j| j.get("count")?.as_u64()).unwrap_or(0)
}

pub static INFO: Mutex<Option<Info>> = Mutex::new(None);
static HWND: AtomicIsize = AtomicIsize::new(0);

pub fn snapshot() -> Option<Info> {
    INFO.lock().ok().and_then(|g| g.clone())
}

pub fn profile_url(id: u64) -> String {
    format!("https://www.roblox.com/users/{id}/profile")
}
pub fn game_url(place: u64) -> String {
    format!("https://www.roblox.com/games/{place}")
}

// ---------------- логи ----------------

#[derive(Default, Clone, PartialEq)]
struct LogState {
    user_id: u64,
    place_id: u64,
    universe_id: u64,
    job_id: String,
    in_game: bool,
    /// время (из лога, UTC) последнего входа/выхода — по нему выбираем «живой» лог
    last_event: String,
    /// когда зашли на этот сервер (UTC из лога)
    joined_at: String,
    /// внешний адрес сервера (UDMUX) — по нему город сервера
    server_ip: String,
}

/// Папки с логами: обычный Roblox и Roblox из Microsoft Store.
fn logs_dirs() -> Vec<(PathBuf, bool)> {
    let mut v = Vec::new();
    let Some(la) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) else { return v };
    v.push((la.join("Roblox").join("logs"), false));
    if let Ok(rd) = std::fs::read_dir(la.join("Packages")) {
        for e in rd.flatten() {
            if e.file_name().to_string_lossy().to_uppercase().starts_with("ROBLOXCORPORATION.ROBLOX") {
                v.push((e.path().join("LocalState").join("logs"), true));
            }
        }
    }
    v
}

/// Точное время файла: Windows обновляет время в списке папки с опозданием, пока Roblox держит лог
/// открытым, поэтому спрашиваем сам файл и берём max(создан, изменён).
fn file_time(p: &PathBuf) -> std::time::SystemTime {
    let m = std::fs::metadata(p);
    let a = m.as_ref().ok().and_then(|m| m.modified().ok());
    let b = m.as_ref().ok().and_then(|m| m.created().ok());
    a.max(b).unwrap_or(std::time::UNIX_EPOCH)
}

/// Время запуска из имени лога: "2.749.0.1425_20261206T012845Z_Player_1FE7A_last.log" → 20261206T012845Z.
fn name_time(name: &str) -> std::time::SystemTime {
    for part in name.split('_') {
        let b = part.as_bytes();
        if b.len() == 16 && b[8] == b'T' && b[15] == b'Z' && part[..8].bytes().all(|c| c.is_ascii_digit()) {
            let iso = format!("{}-{}-{}T{}:{}:{}Z", &part[0..4], &part[4..6], &part[6..8], &part[9..11], &part[11..13], &part[13..15]);
            if let Some(e) = epoch_of(&iso) {
                return std::time::UNIX_EPOCH + Duration::from_secs(e);
            }
        }
    }
    std::time::UNIX_EPOCH
}

/// Лог обработчика вылетов (…_Player_XXXX_CrashHandler_last.log) — в нём игры нет, пропускаем.
fn is_crash_log(name: &str) -> bool {
    name.contains("crashhandler") || name.contains("crash_handler")
}

/// Логи игрока, новые первыми.
fn player_logs() -> Vec<PathBuf> {
    let mut v: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
    for (dir, store) in logs_dirs() {
        let Ok(rd) = std::fs::read_dir(dir) else { continue };
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_lowercase();
            if !n.ends_with(".log") || !(store || n.contains("player")) || is_crash_log(&n) {
                continue;
            }
            let p = e.path();
            // Windows обновляет время изменения открытого лога с опозданием — учитываем и время из имени
            v.push((file_time(&p).max(name_time(&n)), p));
        }
    }
    v.sort_by(|a, b| b.0.cmp(&a.0));
    v.into_iter().map(|(_, p)| p).collect()
}

fn digits_after(s: &str, key: &str) -> Option<u64> {
    let i = s.find(key)? + key.len();
    let d: String = s[i..].chars().skip_while(|c| *c == ' ').take_while(|c| c.is_ascii_digit()).collect();
    d.parse().ok()
}

/// "2025-01-05T12:00:00.123Z,1.23,abcd,6 [FLog::…" → "2025-01-05T12:00:00.123Z"
fn stamp(line: &str) -> &str {
    let t = line.split(',').next().unwrap_or("");
    if t.len() >= 19 && t.starts_with("20") && t.as_bytes().get(10) == Some(&b'T') {
        t
    } else {
        ""
    }
}

/// Строки лога, после которых ты уже не в игре (выход в меню, отключение, вылет с сервера).
/// Новая строка входа «! Joining game» снова ставит «в игре» — так что телепорт не мешает.
const LEAVE_MARKS: [&str; 8] = [
    "leaveUGCGame",
    "Time to disconnect replication data",
    "returnToLuaApp",
    "Disconnection Notification",
    "Sending disconnect with reason",
    "NetworkClient:Remove",
    "Connection lost - Cannot contact server",
    "Lost connection with reason",
];

/// Строка похожа на выход из игры? (для отчёта; строка загрузки игры — точно нет)
fn is_leave_like(l: &str) -> bool {
    let low = l.to_lowercase();
    if low.contains("game_join_loadtime") || low.contains("gamejoinloadtime") || low.contains("! joining game") {
        return false;
    }
    LEAVE_MARKS.iter().any(|m| l.contains(m))
        || ["leaveugc", "disconnect", "returntoluaapp", "doteleport", "shutdown", "lost connection", "luaapp:", "exitgame", "leaving game"]
            .iter()
            .any(|w| low.contains(w))
}

fn parse_line(st: &mut LogState, line: &str) {
    if line.contains("! Joining game '") {
        // ! Joining game '<jobId>' place <placeId> at <ip>
        if let Some(a) = line.find("! Joining game '") {
            let rest = &line[a + 16..];
            if let Some(q) = rest.find('\'') {
                st.job_id = rest[..q].to_string();
            }
        }
        if let Some(p) = digits_after(line, " place ") {
            st.place_id = p;
        }
        st.universe_id = 0;
        st.in_game = true;
        st.server_ip.clear();
        let t = stamp(line);
        if !t.is_empty() {
            st.last_event = t.to_string();
            st.joined_at = t.to_string();
        }
    } else if line.contains("UDMUX Address = ") {
        if let Some(a) = line.find("UDMUX Address = ") {
            let ip: String = line[a + 16..].chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
            if ip.split('.').count() == 4 {
                st.server_ip = ip;
            }
        }
    } else if line.contains("game_join_loadtime") || line.contains("universeid:") {
        if let Some(u) = digits_after(line, "universeid:") {
            st.universe_id = u;
        }
        if let Some(u) = digits_after(line, "userid:") {
            st.user_id = u;
        }
        // загрузка игры завершилась — значит, мы точно в игре (на случай, если строку входа не увидели)
        if line.contains("game_join_loadtime") && st.place_id != 0 {
            st.in_game = true;
        }
        if let Some(p) = digits_after(line, "placeid:") {
            if st.place_id == 0 {
                st.place_id = p;
            }
        }
    } else if line.contains("[FLog::Network] serverId:") || line.contains("Replicator created") {
        // соединение с сервером установлено
        if st.place_id != 0 {
            st.in_game = true;
        }
    } else if LEAVE_MARKS.iter().any(|m| line.contains(m)) {
        st.in_game = false;
        let t = stamp(line);
        if !t.is_empty() {
            st.last_event = t.to_string();
        }
    } else if st.user_id == 0 {
        // запасной вариант: в логе приложения id встречается как userId / UserId
        for key in ["userId=", "\"userId\":", "UserId:", "userid:"] {
            if let Some(u) = digits_after(line, key) {
                if u > 0 {
                    st.user_id = u;
                    break;
                }
            }
        }
    }
}

/// Читаем лог по мере дописывания (только новые байты — почти без нагрузки).
struct Tail {
    path: PathBuf,
    pos: u64,
    carry: String,
    st: LogState,
}

impl Tail {
    fn new(path: PathBuf) -> Tail {
        Tail { path, pos: 0, carry: String::new(), st: LogState::default() }
    }
    fn poll(&mut self) {
        let Ok(mut f) = std::fs::File::open(&self.path) else { return };
        let len = f.metadata().map(|m| m.len()).unwrap_or(0);
        if len < self.pos {
            self.pos = 0;
            self.st = LogState::default();
        }
        // очень большой лог — читаем только последние 32 МБ
        if self.pos == 0 && len > 32 << 20 {
            self.pos = len - (32 << 20);
        }
        if len > self.pos && f.seek(SeekFrom::Start(self.pos)).is_ok() {
            let mut buf = Vec::with_capacity((len - self.pos) as usize);
            if f.take(len - self.pos).read_to_end(&mut buf).is_ok() {
                self.pos += buf.len() as u64;
                let text = std::mem::take(&mut self.carry) + &String::from_utf8_lossy(&buf);
                let mut lines: Vec<&str> = text.split('\n').collect();
                let last = lines.pop().unwrap_or("");
                for l in lines {
                    parse_line(&mut self.st, l);
                }
                self.carry = last.to_string();
            }
        }
    }
}

/// Следим сразу за несколькими свежими логами (Roblox иногда пишет несколько) и берём тот,
/// где последнее событие входа/выхода самое новое.
struct Logs {
    tails: Vec<Tail>,
    user_id: u64,
    pub file: String,
    /// полный путь выбранного лога — по времени изменения видно, «живой» ли он
    pub path: Option<PathBuf>,
}

impl Logs {
    fn poll(&mut self) -> LogState {
        let logs = player_logs();
        let fresh: Vec<PathBuf> = logs.iter().take(3).cloned().collect();
        self.tails.retain(|t| fresh.contains(&t.path));
        for p in &fresh {
            if !self.tails.iter().any(|t| &t.path == p) {
                self.tails.push(Tail::new(p.clone()));
            }
        }
        for t in self.tails.iter_mut() {
            t.poll();
        }
        if self.user_id == 0 {
            // id игрока: из свежих логов, иначе — из старых
            self.user_id = fresh
                .iter()
                .filter_map(|p| self.tails.iter().find(|t| &t.path == p))
                .map(|t| t.st.user_id)
                .find(|u| *u != 0)
                .unwrap_or(0);
            if self.user_id == 0 {
                for old in logs.iter().skip(3).take(6) {
                    if let Ok(t) = std::fs::read(old) {
                        let mut s = LogState::default();
                        for l in String::from_utf8_lossy(&t).lines() {
                            parse_line(&mut s, l);
                        }
                        if s.user_id != 0 {
                            self.user_id = s.user_id;
                            break;
                        }
                    }
                }
            }
        } else if let Some(u) = self.tails.iter().map(|t| t.st.user_id).find(|u| *u != 0 && *u != self.user_id) {
            // зашёл с другого аккаунта
            if fresh.first().and_then(|p| self.tails.iter().find(|t| &t.path == p)).map(|t| t.st.user_id) == Some(u) {
                self.user_id = u;
            }
        }
        let best = self
            .tails
            .iter()
            .filter(|t| !t.st.last_event.is_empty())
            .max_by(|a, b| a.st.last_event.cmp(&b.st.last_event))
            .or_else(|| fresh.first().and_then(|p| self.tails.iter().find(|t| &t.path == p)));
        let mut st = best.map(|t| t.st.clone()).unwrap_or_default();
        self.path = best.map(|t| t.path.clone());
        self.file = best
            .and_then(|t| t.path.file_name())
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if st.user_id == 0 {
            st.user_id = self.user_id;
        }
        st
    }
}

/// Отчёт «что программа видит» — чтобы понять, почему игра не определилась. Без личных данных:
/// только имена файлов логов, найденные служебные строки (вход/выход/сервер) и имена процессов.
pub fn report() -> String {
    use std::fmt::Write;
    let mut o = String::new();
    let now = std::time::SystemTime::now();
    let _ = writeln!(o, "Отчёт Автокликера {} о Roblox\r", env!("CARGO_PKG_VERSION"));
    if let Some(i) = snapshot() {
        let _ = writeln!(
            o,
            "Сейчас: user_id={} in_game={} place={} universe={} сервер={} лог={}\r",
            i.user_id,
            i.in_game,
            i.place_id,
            i.universe_id,
            if i.job_id.is_empty() { "нет" } else { "есть" },
            i.log_file
        );
        let _ = writeln!(
            o,
            "Проверка выхода: лог молчит {} с · API присутствия Roblox: {} · верю API: {} · вышел без строки в логе: {}\r",
            i.log_idle,
            match i.presence {
                0 => "не в сети",
                1 => "в приложении/на сайте",
                2 => "в игре",
                3 => "в Studio",
                _ => "не спрашивал/нет ответа",
            },
            match i.presence_ok {
                1 => "да",
                0 => "нет (API не показывает «в игре» этого аккаунта)",
                _ => "ещё не проверено",
            },
            i.left_quiet
        );
        let _ = writeln!(
            o,
            "Пинг: свой до сервера {} мс (0 — сервер не отвечает на ping) · по списку Roblox {} мс · игроков {}/{}\r",
            i.my_ping, i.server_ping, i.server_players, i.server_max
        );
    }
    let _ = writeln!(
        o,
        "\r\nТекстуры и звуки (графика в самом Roblox: {}):\r{}",
        crate::rbxset::saved_quality().map_or("не знаю".to_string(), |q| if q == 0 { "авто".into() } else { format!("{q} из 10") }),
        crate::rbxtex::diag()
    );
    let _ = writeln!(o, "\r\nОформление Roblox (шрифт, значки):\r{}", crate::rbxui::diag());
    let props: Vec<String> = ["FramerateCap", "SavedQualityLevel", "GraphicsQualityLevel", "ReducedMotion", "PreferredTransparency", "PreferredTextSize"]
        .iter()
        .map(|k| format!("{k}={}", crate::rbxset::prop_now(k).unwrap_or_else(|| "-".into())))
        .collect();
    let _ = writeln!(o, "Настройки самого Roblox (GlobalBasicSettings): {}\r", props.join(", "));
    let _ = writeln!(
        o,
        "Windows: оптимизация оконных игр {}, ускорение мыши {}\r",
        if crate::boost::win_opt_is_on() { "вкл" } else { "выкл" },
        if crate::boost::mouse_accel_on() { "вкл" } else { "выкл" }
    );
    let _ = writeln!(o, "\r\nПроцессы Roblox / лаунчеров:\r");
    let procs = crate::boost::roblox_launches();
    if procs.is_empty() {
        let _ = writeln!(o, "  (нет)\r");
    }
    for (n, p, j) in procs {
        let _ = writeln!(o, "  {n} placeId={} сервер_в_команде={}\r", p.map_or("-".into(), |p| p.to_string()), j.is_some());
    }
    for e in crate::boost::roblox_exe_paths() {
        let _ = writeln!(o, "  запущен из: {}\r", hide_user(&e.display().to_string()));
    }
    let _ = writeln!(o, "\r\nПапки логов:\r");
    for (d, store) in logs_dirs() {
        let n = std::fs::read_dir(&d).map(|r| r.count()).ok();
        let _ = writeln!(o, "  {} (Store: {store}) файлов: {}\r", d.display(), n.map_or("папки нет".into(), |n| n.to_string()));
    }
    let logs = player_logs();
    let crash = logs_dirs()
        .iter()
        .filter_map(|(d, _)| std::fs::read_dir(d).ok())
        .flat_map(|r| r.flatten())
        .filter(|e| is_crash_log(&e.file_name().to_string_lossy().to_lowercase()))
        .count();
    let _ = writeln!(o, "\r\nСвежие логи игрока (всего {}, логи вылетов CrashHandler пропущены: {crash}):\r", logs.len());
    for (k, p) in logs.iter().take(6).enumerate() {
        let size = std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
        let age = now.duration_since(file_time(p)).map(|d| d.as_secs()).unwrap_or(0);
        let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let _ = writeln!(o, "  {name} — {} КБ, изменён {age} с назад\r", size / 1024);
        if k >= 3 {
            continue;
        }
        let Ok(mut f) = std::fs::File::open(p) else {
            let _ = writeln!(o, "    не открывается\r");
            continue;
        };
        let start = size.saturating_sub(16 << 20);
        let mut buf = Vec::new();
        if f.seek(SeekFrom::Start(start)).is_ok() {
            let _ = f.read_to_end(&mut buf);
        }
        let text = String::from_utf8_lossy(&buf);
        let mut st = LogState::default();
        let mut marks: Vec<String> = Vec::new();
        let keys = [
            "! Joining game",
            "game_join_loadtime",
            "UDMUX Address",
            "serverId:",
            "Replicator created",
            "leaveUGCGameInternal",
            "Time to disconnect replication data",
            "doTeleport",
        ];
        let mut counts = [0usize; 8];
        for l in text.lines() {
            parse_line(&mut st, l);
            if let Some(i) = keys.iter().position(|k| l.contains(k)) {
                counts[i] += 1;
                // строку целиком не берём — только время и событие
                marks.push(format!("{} {}", stamp(l), keys[i]));
            }
        }
        let c: Vec<String> = keys.iter().zip(counts).map(|(k, n)| format!("{k}: {n}")).collect();
        let _ = writeln!(o, "    строк: {} · {}\r", text.lines().count(), c.join(" · "));
        let _ = writeln!(
            o,
            "    понял: place={} universe={} в_игре={} последнее_событие={} user={}\r",
            st.place_id,
            st.universe_id,
            st.in_game,
            st.last_event,
            st.user_id != 0
        );
        for m in marks.iter().rev().take(6).rev() {
            let _ = writeln!(o, "    · {m}\r");
        }
        // что Roblox пишет про свои файлы (текстуры, небо, звуки) и ошибки загрузки
        let tex: Vec<&str> = text.lines().filter(|l| is_content_line(l)).collect();
        if !tex.is_empty() {
            let _ = writeln!(o, "    про файлы/ошибки ({} строк):\r", tex.len());
            let mut seen: Vec<String> = Vec::new();
            for l in tex.iter() {
                let m = mask_line(l, 150);
                if seen.contains(&m) {
                    continue;
                }
                seen.push(m);
            }
            for m in seen.iter().rev().take(20).rev() {
                let _ = writeln!(o, "      {m}\r");
            }
        }
        if k == 0 && !text.contains("! Joining game") {
            let _ = writeln!(o, "    в игру не зашёл — последние строки:\r");
            for l in text.lines().rev().take(20).collect::<Vec<_>>().into_iter().rev() {
                let _ = writeln!(o, "      {} {}\r", stamp(l), mask_line(l, 120));
            }
        }
        // что Roblox писал после последнего входа: только время, раздел и начало строки (цифры скрыты)
        if k == 0 {
            if let Some(start) = text.rfind("! Joining game") {
                let after: Vec<&str> = text[start..].lines().skip(1).collect();
                let pick: Vec<&str> = after
                    .iter()
                    .copied()
                    .filter(|l| is_leave_like(l))
                    .collect();
                let _ = writeln!(o, "    после входа строк: {}, похожих на выход: {}\r", after.len(), pick.len());
                let mask = |l: &str| -> String {
                    let body = l.splitn(2, " [").nth(1).map(|b| format!("[{b}")).unwrap_or_default();
                    body.chars().take(90).map(|c| if c.is_ascii_digit() { '#' } else { c }).collect()
                };
                for l in pick.iter().rev().take(15).rev() {
                    let _ = writeln!(o, "      {} {}\r", stamp(l), mask(l));
                }
                let _ = writeln!(o, "    последние строки лога:\r");
                for l in after.iter().rev().take(12).rev() {
                    let _ = writeln!(o, "      {} {}\r", stamp(l), mask(l));
                }
            }
        }
    }
    o
}

/// Строка лога про файлы Roblox или ошибку загрузки.
fn is_content_line(l: &str) -> bool {
    let low = l.to_lowercase();
    ["rbxasset", "textures", "sky512", ".dds", ".tex", "platformcontent", "content\\", "contentprovider", "failed to load", "flog::error", "crash", "corrupt"]
        .iter()
        .any(|k| low.contains(k))
}

/// Раздел и текст строки без цифр и без имени пользователя Windows.
fn mask_line(l: &str, max: usize) -> String {
    let body = l.splitn(2, " [").nth(1).map(|b| format!("[{b}")).unwrap_or_else(|| l.to_string());
    let body = hide_user(&body);
    body.chars().take(max).map(|c| if c.is_ascii_digit() { '#' } else { c }).collect()
}

/// C:\Users\<имя>\… → %USERPROFILE%\…
fn hide_user(s: &str) -> String {
    let low = s.to_lowercase();
    if let Some(i) = low.find("\\users\\") {
        if let (Some(rest), Some(head)) = (s.get(i + 7..), s.get(..i.saturating_sub(2))) {
            if let Some(j) = rest.find('\\') {
                return format!("{head}%USERPROFILE%{}", &rest[j..]);
            }
        }
    }
    s.to_string()
}

/// "2025-01-05T12:00:00.123Z" → секунды с 1970 (UTC)
fn epoch_of(iso: &str) -> Option<u64> {
    let n = |a: usize, b: usize| iso.get(a..b)?.parse::<i64>().ok();
    let (y, mo, d, h, mi, s) = (n(0, 4)?, n(5, 7)?, n(8, 10)?, n(11, 13)?, n(14, 16)?, n(17, 19)?);
    // дни от 1970-01-01 (алгоритм Хиннанта)
    let y2 = if mo <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * (if mo > 2 { mo - 3 } else { mo + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    let t = days * 86400 + h * 3600 + mi * 60 + s;
    (t > 0).then_some(t as u64)
}

/// Сколько секунд прошло с момента из лога.
pub fn since(iso: &str) -> Option<u64> {
    let t = epoch_of(iso)?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    now.checked_sub(t)
}

// ---------------- API Roblox ----------------

pub fn decode_image(bytes: &[u8]) -> Option<Img> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        let mut dec = png::Decoder::new(std::io::Cursor::new(bytes));
        dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut r = dec.read_info().ok()?;
        let mut buf = vec![0u8; r.output_buffer_size()];
        let fi = r.next_frame(&mut buf).ok()?;
        let (w, h) = (fi.width as i32, fi.height as i32);
        let data = &buf[..fi.buffer_size()];
        let rgba: Vec<u8> = match fi.color_type {
            png::ColorType::Rgba => data.to_vec(),
            png::ColorType::Rgb => data.chunks_exact(3).flat_map(|c| [c[0], c[1], c[2], 255]).collect(),
            png::ColorType::GrayscaleAlpha => data.chunks_exact(2).flat_map(|c| [c[0], c[0], c[0], c[1]]).collect(),
            png::ColorType::Grayscale => data.iter().flat_map(|&g| [g, g, g, 255]).collect(),
            _ => return None,
        };
        if rgba.len() < (w * h * 4) as usize {
            return None;
        }
        Some(Img::from_rgba(w, h, &rgba))
    } else if bytes.starts_with(&[0xFF, 0xD8]) {
        let mut d = jpeg_decoder::Decoder::new(std::io::Cursor::new(bytes));
        let px = d.decode().ok()?;
        let info = d.info()?;
        let (w, h) = (info.width as i32, info.height as i32);
        let rgba: Vec<u8> = match info.pixel_format {
            jpeg_decoder::PixelFormat::RGB24 => px.chunks_exact(3).flat_map(|c| [c[0], c[1], c[2], 255]).collect(),
            jpeg_decoder::PixelFormat::L8 => px.iter().flat_map(|&g| [g, g, g, 255]).collect(),
            jpeg_decoder::PixelFormat::CMYK32 => px
                .chunks_exact(4)
                .flat_map(|c| {
                    let k = 255 - c[3] as u32;
                    let f = |v: u8| ((255 - v as u32) * k / 255) as u8;
                    [f(c[0]), f(c[1]), f(c[2]), 255]
                })
                .collect(),
            _ => return None,
        };
        Some(Img::from_rgba(w, h, &rgba))
    } else {
        None
    }
}

/// Картинка-миниатюра из API thumbnails (state Completed → imageUrl).
fn thumb(api: &str) -> Option<Img> {
    let j = get_json(api)?;
    let d = j.get("data")?.get(0)?;
    if d.get("state")?.as_str()? != "Completed" {
        return None;
    }
    let url = d.get("imageUrl")?.as_str()?;
    decode_image(&get(url)?)
}

fn fetch_user(info: &mut Info, id: u64) -> bool {
    let mut ok = true;
    if let Some(j) = get_json(&format!("https://users.roblox.com/v1/users/{id}")) {
        info.user_name = j.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
        info.display = j.get("displayName").and_then(|v| v.as_str()).unwrap_or("").to_string();
        info.about = j.get("description").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        info.joined = date_ru(j.get("created").and_then(|v| v.as_str()).unwrap_or(""));
    } else {
        ok = false;
    }
    info.avatar = thumb(&format!(
        "https://thumbnails.roblox.com/v1/users/avatar-headshot?userIds={id}&size=150x150&format=Png&isCircular=false"
    ));
    info.friends = count(&format!("https://friends.roblox.com/v1/users/{id}/friends/count"));
    info.followers = count(&format!("https://friends.roblox.com/v1/users/{id}/followers/count"));
    info.following = count(&format!("https://friends.roblox.com/v1/users/{id}/followings/count"));
    info.avatar_full = thumb(&format!(
        "https://thumbnails.roblox.com/v1/users/avatar?userIds={id}&size=420x420&format=Png&isCircular=false"
    ));
    ok && info.avatar.is_some()
}

fn fetch_game(info: &mut Info, mut universe: u64, place: u64) -> bool {
    if universe == 0 && place != 0 {
        universe = get_json(&format!("https://apis.roblox.com/universes/v1/places/{place}/universe"))
            .and_then(|j| j.get("universeId")?.as_u64())
            .unwrap_or(0);
    }
    if universe == 0 {
        return false;
    }
    info.universe_id = universe;
    let mut ok = false;
    if let Some(j) = get_json(&format!("https://games.roblox.com/v1/games?universeIds={universe}")) {
        if let Some(g) = j.get("data").and_then(|d| d.get(0)) {
            info.game_name = g.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
            info.creator = g.pointer("/creator/name").and_then(|v| v.as_str()).unwrap_or("").to_string();
            info.playing = g.get("playing").and_then(|v| v.as_u64()).unwrap_or(0);
            info.visits = g.get("visits").and_then(|v| v.as_u64()).unwrap_or(0);
            info.game_about = g.get("description").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
            info.max_players = g.get("maxPlayers").and_then(|v| v.as_u64()).unwrap_or(0);
            info.favorites = g.get("favoritedCount").and_then(|v| v.as_u64()).unwrap_or(0);
            info.updated = date_ru(g.get("updated").and_then(|v| v.as_str()).unwrap_or(""));
            info.genre = g.get("genre").and_then(|v| v.as_str()).unwrap_or("").to_string();
            if info.place_id == 0 {
                info.place_id = g.get("rootPlaceId").and_then(|v| v.as_u64()).unwrap_or(0);
            }
            ok = true;
        }
    }
    if let Some(j) = get_json(&format!("https://games.roblox.com/v1/games/votes?universeIds={universe}")) {
        info.up_votes = j.pointer("/data/0/upVotes").and_then(|v| v.as_u64()).unwrap_or(0);
        info.down_votes = j.pointer("/data/0/downVotes").and_then(|v| v.as_u64()).unwrap_or(0);
    }
    info.thumb = get_json(&format!(
        "https://thumbnails.roblox.com/v1/games/multiget/thumbnails?universeIds={universe}&countPerUniverse=1&defaults=true&size=768x432&format=Png&isCircular=false"
    ))
    .and_then(|j| {
        let t = j.pointer("/data/0/thumbnails/0")?;
        if t.get("state")?.as_str()? != "Completed" {
            return None;
        }
        decode_image(&get(t.get("imageUrl")?.as_str()?)?)
    });
    info.icon = thumb(&format!(
        "https://thumbnails.roblox.com/v1/games/icons?universeIds={universe}&size=150x150&format=Png&isCircular=false"
    ));
    ok
}

fn publish(info: &Info) {
    if let Ok(mut g) = INFO.lock() {
        *g = Some(info.clone());
    }
    let h = HWND.load(Relaxed);
    if h != 0 {
        unsafe {
            PostMessageW(h as _, WM_APP_RBXINFO, 0, 0);
        }
    }
}

/// Фоновый поток: раз в 3 с смотрим лог (только новые строки), при смене — спрашиваем roblox.com.
pub fn spawn(hwnd: isize) {
    HWND.store(hwnd, Relaxed);
    let _ = std::thread::Builder::new().name("rbxinfo".into()).spawn(|| {
        let mut logs = Logs { tails: Vec::new(), user_id: 0, file: String::new(), path: None };
        // выход «молча»: Roblox при возврате в меню иногда ничего не пишет в лог, а процесс живёт.
        // Тогда спрашиваем открытый API присутствия Roblox. Сначала проверяем, что он вообще
        // показывает «в игре» для этого аккаунта (сразу после входа, пока лог «живой»),
        // и только тогда верим его «не в игре».
        let mut info_presence: (i8, i8) = (-1, -1); // (последний ответ, можно ли верить)
        let mut presence_job = String::new(); // для какого входа уже проверили «можно ли верить»
        let mut presence_next = Instant::now();
        let mut left_quiet = false;
        let mut ping_next = Instant::now();
        let mut ping_fail = 0u32;
        let mut server_done = String::new();
        let mut server_retry = Instant::now();
        let mut ip_done = String::new();
        let mut info = Info::default();
        let mut user_done = 0u64;
        let mut game_done: (u64, u64) = (0, 0);
        let mut retry_user = Instant::now();
        let mut retry_game = Instant::now();
        let mut refresh = Instant::now();
        let mut first = true;
        loop {
            let mut st = logs.poll();
            // Roblox закрыт — значит, точно не в игре (лог мог оборваться без строки выхода)
            if !crate::boost::roblox_running() {
                st.in_game = false;
            } else if st.place_id == 0 {
                // в логе входа не нашли — запасной вариант: номер игры из командной строки Roblox
                // (так бывает при запуске с сайта или через лаунчер)
                let found = crate::boost::roblox_launches()
                    .into_iter()
                    .filter(|(n, _, _)| n == "robloxplayerbeta.exe" || n == "windows10universal.exe")
                    .find_map(|(_, p, j)| p.map(|p| (p, j)));
                if let Some((p, j)) = found {
                    st.place_id = p;
                    st.in_game = true;
                    if st.job_id.is_empty() {
                        st.job_id = j.unwrap_or_default();
                    }
                }
            }
            // сколько лог молчит
            let idle = logs
                .path
                .as_ref()
                .and_then(|p| std::fs::metadata(p).ok())
                .and_then(|m| m.modified().ok())
                .and_then(|t| std::time::SystemTime::now().duration_since(t).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let since_join = since(&st.joined_at).unwrap_or(u64::MAX);
            if !st.in_game || st.joined_at != presence_job && idle < QUIET_SECS {
                // новый вход или вышли по логу — всё заново
                left_quiet = false;
            }
            if st.in_game && st.user_id != 0 && Instant::now() >= presence_next {
                let calibrate = st.joined_at != presence_job && idle < 60 && since_join < 15 * 60;
                let quiet = idle >= QUIET_SECS;
                if calibrate || quiet {
                    let p = presence(st.user_id).map(|v| v as i8).unwrap_or(-1);
                    info_presence.0 = p;
                    if calibrate && p >= 0 {
                        presence_job = st.joined_at.clone();
                        info_presence.1 = (p == 2) as i8;
                    } else if quiet && p == 2 {
                        // API видит «в игре» — значит ему можно верить и дальше
                        info_presence.1 = 1;
                        left_quiet = false;
                    }
                    if quiet && info_presence.1 == 1 && (p == 0 || p == 1) {
                        left_quiet = true;
                    }
                    presence_next = Instant::now() + Duration::from_secs(if quiet { 30 } else { 20 });
                }
            }
            if idle < 30 {
                // лог снова пишется — игрок точно жив в игре (или вышел по строке выхода)
                left_quiet = false;
            }
            if left_quiet {
                st.in_game = false;
            }
            let mut changed = first;
            first = false;
            if info.log_idle / 30 != idle / 30
                || info.presence != info_presence.0
                || info.presence_ok != info_presence.1
                || info.left_quiet != left_quiet
            {
                info.log_idle = idle;
                info.presence = info_presence.0;
                info.presence_ok = info_presence.1;
                info.left_quiet = left_quiet;
                // только для отчёта — окно не перерисовываем
                publish(&info);
            }
            if logs.file != info.log_file {
                info.log_file = logs.file.clone();
                changed = true;
            }
            if st.in_game != info.in_game || st.job_id != info.job_id || st.joined_at != info.joined_at {
                info.in_game = st.in_game;
                info.job_id = st.job_id.clone();
                info.joined_at = st.joined_at.clone();
                if !st.in_game {
                    info.server_state = 0;
                    info.faces.clear();
                }
                changed = true;
            }
            // город сервера
            if st.in_game && !st.server_ip.is_empty() && st.server_ip != ip_done {
                ip_done = st.server_ip.clone();
                info.server_ip = st.server_ip.clone();
                info.my_ping = 0;
                ping_fail = 0;
                ping_next = Instant::now();
                info.server_loc = locate(&st.server_ip);
                changed = true;
            }
            // свой настоящий пинг до сервера — раз в 5 секунд (если сервер не отвечает на ping —
            // реже, и показываем пинг из списка серверов Roblox)
            if st.in_game && !info.server_ip.is_empty() && Instant::now() >= ping_next {
                let p = icmp_ping(&info.server_ip).unwrap_or(0);
                ping_fail = if p == 0 { ping_fail + 1 } else { 0 };
                if p != info.my_ping {
                    info.my_ping = p;
                    changed = true;
                }
                ping_next = Instant::now() + Duration::from_secs(if ping_fail >= 3 { 30 } else { 5 });
            } else if !st.in_game && info.my_ping != 0 {
                info.my_ping = 0;
                changed = true;
            }
            // свой сервер в списке серверов игры (раз при входе и раз в 30 секунд)
            if st.in_game && st.place_id != 0 && !st.job_id.is_empty() && Instant::now() >= server_retry {
                let new = st.job_id != server_done;
                if new {
                    info.server_state = 1;
                    info.faces.clear();
                    publish(&info);
                }
                let ok = fetch_server(&mut info, st.place_id, &st.job_id);
                info.server_state = if ok { 2 } else { 3 };
                if ok {
                    info.server_at = Some(Instant::now());
                }
                server_done = st.job_id.clone();
                server_retry = Instant::now() + Duration::from_secs(if ok { 30 } else { 90 });
                changed = true;
            }
            if st.job_id != server_done && !st.job_id.is_empty() {
                server_retry = Instant::now();
            }
            if st.user_id != 0 && st.user_id != user_done && Instant::now() >= retry_user {
                info.user_id = st.user_id;
                if fetch_user(&mut info, st.user_id) {
                    user_done = st.user_id;
                } else {
                    retry_user = Instant::now() + Duration::from_secs(20);
                }
                changed = true;
            }
            let key = (st.place_id, st.universe_id);
            if st.in_game && st.place_id != 0 && key != game_done && Instant::now() >= retry_game {
                if st.place_id != game_done.0 {
                    info.place_id = st.place_id;
                    info.game_name.clear();
                    info.icon = None;
                    info.thumb = None;
                    info.game_about.clear();
                }
                if fetch_game(&mut info, st.universe_id, st.place_id) {
                    game_done = key;
                    refresh = Instant::now() + Duration::from_secs(30);
                } else {
                    retry_game = Instant::now() + Duration::from_secs(15);
                }
                changed = true;
            }
            if st.in_game && info.universe_id != 0 && Instant::now() >= refresh {
                // сколько людей онлайн во всей игре — раз в 30 секунд
                if let Some(j) = get_json(&format!("https://games.roblox.com/v1/games?universeIds={}", info.universe_id)) {
                    if let Some(p) = j.pointer("/data/0/playing").and_then(|v| v.as_u64()) {
                        if p != info.playing {
                            info.playing = p;
                            changed = true;
                        }
                    }
                }
                refresh = Instant::now() + Duration::from_secs(30);
            }
            if changed {
                publish(&info);
            }
            std::thread::sleep(Duration::from_secs(3));
        }
    });
}
