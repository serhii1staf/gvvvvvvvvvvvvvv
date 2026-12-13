//! FFmpeg — «профессиональный» движок для ИИ-монтажа: плавные наезды, замедление в момент убийства,
//! красивые переходы, цвет, музыка в бит. Скачивается один раз (~30 МБ, официальная сборка с GitHub)
//! в %LOCALAPPDATA%\AutoClicker\ffmpeg. Нет интернета — монтаж собирается встроенным движком Windows.

use std::io::{BufRead, Read};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// Статическая сборка FFmpeg 6.1 для Windows (gzip одного exe), проект ffmpeg-static.
const URL: &str = "https://github.com/eugeneware/ffmpeg-static/releases/download/b6.1.1/ffmpeg-win32-x64.gz";
const GZ_SIZE: u64 = 29_581_307;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const BELOW_NORMAL: u32 = 0x0000_4000;

/// Ход скачивания (байт скачано / всего) — для панели монтажа.
pub static DL_GOT: AtomicU64 = AtomicU64::new(0);
pub static DL_TOTAL: AtomicU64 = AtomicU64::new(0);

fn dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("AutoClicker").join("ffmpeg")
}

fn exe() -> PathBuf {
    dir().join("ffmpeg.exe")
}

fn works(p: &Path) -> bool {
    Command::new(p)
        .arg("-version")
        .creation_flags(CREATE_NO_WINDOW)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .map(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).contains("ffmpeg version"))
        .unwrap_or(false)
}

/// Уже есть (рядом с программой или скачан раньше)?
pub fn ready() -> Option<PathBuf> {
    if let Some(p) = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("ffmpeg.exe"))) {
        if p.exists() && works(&p) {
            return Some(p);
        }
    }
    let p = exe();
    (p.exists() && std::fs::metadata(&p).map(|m| m.len() > 20 << 20).unwrap_or(false)).then_some(p)
}

/// Скачать (один раз) и вернуть путь к ffmpeg.exe.
pub fn ensure() -> Result<PathBuf, String> {
    if let Some(p) = ready() {
        return Ok(p);
    }
    let d = dir();
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let gz = d.join("ffmpeg.gz.part");
    DL_TOTAL.store(GZ_SIZE, Relaxed);
    let mut last = String::new();
    let mut ok = false;
    for _ in 0..2 {
        match crate::net::download(URL, &gz, |g, t| {
            DL_GOT.store(g, Relaxed);
            if t > 0 {
                DL_TOTAL.store(t, Relaxed);
            }
        }) {
            Ok(n) if n == GZ_SIZE => {
                ok = true;
                break;
            }
            Ok(n) => last = format!("скачалось {n} байт вместо {GZ_SIZE}"),
            Err(e) => last = e,
        }
    }
    if !ok {
        let _ = std::fs::remove_file(&gz);
        return Err(format!("не скачался FFmpeg: {last}"));
    }
    let part = d.join("ffmpeg.exe.part");
    {
        let f = std::fs::File::open(&gz).map_err(|e| e.to_string())?;
        let mut dec = flate2::read::GzDecoder::new(std::io::BufReader::new(f));
        let mut out = std::io::BufWriter::new(std::fs::File::create(&part).map_err(|e| e.to_string())?);
        std::io::copy(&mut dec, &mut out).map_err(|e| format!("не распаковался FFmpeg: {e}"))?;
    }
    let _ = std::fs::remove_file(&gz);
    if !works(&part) {
        let _ = std::fs::remove_file(&part);
        return Err("скачанный FFmpeg не запускается (антивирус?)".into());
    }
    let p = exe();
    let _ = std::fs::remove_file(&p);
    std::fs::rename(&part, &p).map_err(|e| e.to_string())?;
    Ok(p)
}

fn cmd(ff: &Path) -> Command {
    let mut c = Command::new(ff);
    c.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL);
    c
}

/// Есть ли в файле звук.
pub fn has_audio(ff: &Path, file: &Path) -> bool {
    cmd(ff)
        .args(["-hide_banner", "-i"])
        .arg(file)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map(|o| String::from_utf8_lossy(&o.stderr).contains("Audio:"))
        .unwrap_or(false)
}

/// Звук файла (первые `secs` с) моно 16 бит с частотой `rate` — для поиска темпа.
pub fn pcm_mono(ff: &Path, file: &Path, secs: f64, rate: u32) -> Option<Vec<i16>> {
    let o = cmd(ff)
        .args(["-hide_banner", "-loglevel", "error", "-t", &format!("{secs:.1}"), "-i"])
        .arg(file)
        .args(["-vn", "-ac", "1", "-ar", &rate.to_string(), "-f", "s16le", "-"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if o.stdout.len() < 4 {
        return None;
    }
    Some(o.stdout.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect())
}

/// Длительность файла по выводу ffmpeg (с).
pub fn duration(ff: &Path, file: &Path) -> Option<f64> {
    let o = cmd(ff).args(["-hide_banner", "-i"]).arg(file).stdout(Stdio::null()).stderr(Stdio::piped()).output().ok()?;
    let s = String::from_utf8_lossy(&o.stderr);
    let i = s.find("Duration: ")? + 10;
    let t = s.get(i..i + 11)?;
    let mut it = t.split(':');
    let h: f64 = it.next()?.parse().ok()?;
    let m: f64 = it.next()?.parse().ok()?;
    let sec: f64 = it.next()?.trim_end_matches(',').parse().ok()?;
    Some(h * 3600.0 + m * 60.0 + sec)
}

/// Запустить ffmpeg; `total` — ожидаемая длина результата (с), `progress(0..1)`.
pub fn run(ff: &Path, args: &[String], total: f64, mut progress: impl FnMut(f32)) -> Result<(), String> {
    let mut child = cmd(ff)
        .args(["-hide_banner", "-y", "-nostats", "-loglevel", "error", "-progress", "pipe:1"])
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("FFmpeg не запустился: {e}"))?;
    let mut err = child.stderr.take();
    let err_th = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(e) = err.as_mut() {
            let _ = e.read_to_string(&mut s);
        }
        s
    });
    if let Some(out) = child.stdout.take() {
        for line in std::io::BufReader::new(out).lines().map_while(Result::ok) {
            if let Some(v) = line.strip_prefix("out_time_us=").or_else(|| line.strip_prefix("out_time_ms=")) {
                if let Ok(us) = v.trim().parse::<f64>() {
                    progress(((us / 1e6) / total.max(0.1)).clamp(0.0, 1.0) as f32);
                }
            }
        }
    }
    let st = child.wait().map_err(|e| e.to_string())?;
    let log = err_th.join().unwrap_or_default();
    if st.success() {
        Ok(())
    } else {
        let tail: Vec<&str> = log.lines().filter(|l| !l.trim().is_empty()).collect();
        let tail = tail[tail.len().saturating_sub(3)..].join(" / ");
        Err(format!("FFmpeg: {}", if tail.is_empty() { format!("код {:?}", st.code()) } else { tail.chars().take(400).collect() }))
    }
}
