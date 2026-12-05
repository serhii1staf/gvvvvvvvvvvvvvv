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
}

fn logs_dir() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Roblox").join("logs"))
}

/// Логи игрока, новые первыми.
fn player_logs() -> Vec<PathBuf> {
    let Some(dir) = logs_dir() else { return Vec::new() };
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut v: Vec<(std::time::SystemTime, PathBuf)> = rd
        .flatten()
        .filter(|e| {
            let n = e.file_name().to_string_lossy().to_lowercase();
            n.contains("player") && n.ends_with(".log")
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    v.sort_by(|a, b| b.0.cmp(&a.0));
    v.into_iter().map(|(_, p)| p).collect()
}

fn digits_after(s: &str, key: &str) -> Option<u64> {
    let i = s.find(key)? + key.len();
    let d: String = s[i..].chars().skip_while(|c| *c == ' ').take_while(|c| c.is_ascii_digit()).collect();
    d.parse().ok()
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
    } else if line.contains("game_join_loadtime") || line.contains("universeid:") {
        if let Some(u) = digits_after(line, "universeid:") {
            st.universe_id = u;
        }
        if let Some(u) = digits_after(line, "userid:") {
            st.user_id = u;
        }
    } else if line.contains("leaveUGCGameInternal") || line.contains("Time to disconnect replication data") {
        st.in_game = false;
    } else if st.user_id == 0 {
        // запасной вариант: в логе приложения id встречается как userId / UserId
        for key in ["userId=", "\"userId\":", "UserId:"] {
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
    path: Option<PathBuf>,
    pos: u64,
    carry: String,
    st: LogState,
}

impl Tail {
    fn poll(&mut self) -> LogState {
        let logs = player_logs();
        let Some(newest) = logs.first().cloned() else { return self.st.clone() };
        if self.path.as_ref() != Some(&newest) {
            // новый запуск Roblox: начинаем новый файл, id пользователя помним
            let user = self.st.user_id;
            self.path = Some(newest.clone());
            self.pos = 0;
            self.carry.clear();
            self.st = LogState { user_id: user, ..Default::default() };
            // если в старых логах был id, а в новом его ещё нет
            if user == 0 {
                for old in logs.iter().skip(1).take(6) {
                    if let Ok(t) = std::fs::read(old) {
                        let mut s = LogState::default();
                        for l in String::from_utf8_lossy(&t).lines() {
                            parse_line(&mut s, l);
                        }
                        if s.user_id != 0 {
                            self.st.user_id = s.user_id;
                            break;
                        }
                    }
                }
            }
        }
        if let Ok(mut f) = std::fs::File::open(&newest) {
            let len = f.metadata().map(|m| m.len()).unwrap_or(0);
            if len < self.pos {
                self.pos = 0;
            }
            // очень большой лог — читаем только последние 8 МБ
            if self.pos == 0 && len > 8 << 20 {
                self.pos = len - (8 << 20);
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
        self.st.clone()
    }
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
        let mut tail = Tail { path: None, pos: 0, carry: String::new(), st: LogState::default() };
        let mut info = Info::default();
        let mut user_done = 0u64;
        let mut game_done: (u64, u64) = (0, 0);
        let mut retry_user = Instant::now();
        let mut retry_game = Instant::now();
        let mut refresh = Instant::now();
        let mut first = true;
        loop {
            let st = tail.poll();
            let mut changed = first;
            first = false;
            if st.in_game != info.in_game || st.job_id != info.job_id {
                info.in_game = st.in_game;
                info.job_id = st.job_id.clone();
                changed = true;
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
                    refresh = Instant::now() + Duration::from_secs(60);
                } else {
                    retry_game = Instant::now() + Duration::from_secs(15);
                }
                changed = true;
            } else if st.in_game && info.universe_id != 0 && Instant::now() >= refresh {
                // сколько людей онлайн — обновляем раз в минуту
                if let Some(j) = get_json(&format!("https://games.roblox.com/v1/games?universeIds={}", info.universe_id)) {
                    if let Some(p) = j.pointer("/data/0/playing").and_then(|v| v.as_u64()) {
                        if p != info.playing {
                            info.playing = p;
                            changed = true;
                        }
                    }
                }
                refresh = Instant::now() + Duration::from_secs(60);
            }
            if changed {
                publish(&info);
            }
            std::thread::sleep(Duration::from_secs(3));
        }
    });
}
