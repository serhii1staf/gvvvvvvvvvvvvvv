//! Музыка для ИИ-монтажа. Программа сама «пишет» трек — без авторских прав и без интернета:
//! бочка, хлопки, хэты, бас, аккорды, арпеджио. Три настроения: «драйв» (энергичный, 128 BPM),
//! «фонк» (ковбелл и 808, 130 BPM) и «чил» (спокойный lo-fi, 88 BPM). Бит начинается ровно с 0 с —
//! монтаж режет куски точно в долю.
//! Свои треки можно положить в папку «Видео\AutoClicker\Музыка» — ИИ выберет подходящий.

use std::f32::consts::TAU;
use std::path::{Path, PathBuf};

const SR: usize = 44_100;

/// Названия стилей, которые понимает ИИ.
pub const STYLES: [&str; 3] = ["drive", "phonk", "chill"];

/// Слово из плана ИИ / идеи пользователя → стиль (или "none" — без музыки).
pub fn style_of(s: &str) -> &'static str {
    let l = s.to_lowercase();
    if l.contains("none") || l.contains("без муз") || l.contains("no music") || l.contains("тишин") {
        "none"
    } else if l.contains("phonk") || l.contains("фонк") || l.contains("drift") || l.contains("дрифт") {
        "phonk"
    } else if l.contains("chill") || l.contains("чил") || l.contains("lofi") || l.contains("lo-fi") || l.contains("лоуф") || l.contains("спокой") {
        "chill"
    } else {
        "drive"
    }
}

pub fn bpm_of(style: &str) -> f64 {
    match style {
        "phonk" => 130.0,
        "chill" => 88.0,
        _ => 128.0,
    }
}

/// Папка со своими треками пользователя.
pub fn user_dir() -> PathBuf {
    crate::rec::out_dir().join("Музыка")
}

/// Свои треки (mp3, wav, m4a, ogg, flac), по имени.
pub fn user_tracks() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(user_dir())
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| {
                    let e = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
                    matches!(e.as_str(), "mp3" | "wav" | "m4a" | "aac" | "ogg" | "flac" | "wma")
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// Детерминированный «белый шум» по номеру сэмпла.
fn hn(i: usize, seed: u32) -> f32 {
    let mut x = (i as u32).wrapping_mul(0x9E37_79B1) ^ seed;
    x ^= x >> 15;
    x = x.wrapping_mul(0x85EB_CA77);
    x ^= x >> 13;
    x = x.wrapping_mul(0xC2B2_AE3D);
    x ^= x >> 16;
    (x as f32 / u32::MAX as f32) * 2.0 - 1.0
}

fn midi(m: f32) -> f32 {
    440.0 * 2f32.powf((m - 69.0) / 12.0)
}

/// Пилообразная волна из гармоник (без «цифрового» звона).
fn saw(ph: f32, harm: usize) -> f32 {
    let mut s = 0.0;
    for k in 1..=harm {
        s += (ph * k as f32).sin() / k as f32;
    }
    s * 0.55
}

/// Квадрат из нечётных гармоник.
fn square(ph: f32, harm: usize) -> f32 {
    let mut s = 0.0;
    let mut k = 1;
    while k <= harm {
        s += (ph * k as f32).sin() / k as f32;
        k += 2;
    }
    s * 0.8
}

struct Bus {
    l: Vec<f32>,
    r: Vec<f32>,
}

impl Bus {
    fn new(n: usize) -> Bus {
        Bus { l: vec![0.0; n], r: vec![0.0; n] }
    }
    /// Сыграть звук с секунды `at` длиной `len` с; `gen(t, i)` — сэмпл в момент t от начала звука.
    fn add(&mut self, at: f64, len: f32, vol: f32, pan: f32, mut gen: impl FnMut(f32, usize) -> f32) {
        let start = (at * SR as f64).round() as usize;
        let n = (len * SR as f32) as usize;
        let (gl, gr) = ((1.0 - pan).min(1.0) * vol, (1.0 + pan).min(1.0) * vol);
        for k in 0..n {
            let i = start + k;
            if i >= self.l.len() {
                break;
            }
            let v = gen(k as f32 / SR as f32, i);
            self.l[i] += v * gl;
            self.r[i] += v * gr;
        }
    }
}

fn kick(t: f32, i: usize, soft: bool) -> f32 {
    let (f0, f1, k) = if soft { (52.0, 70.0, 24.0) } else { (46.0, 120.0, 30.0) };
    let ph = TAU * (f0 * t + f1 / k * (1.0 - (-k * t).exp()));
    let body = ph.sin() * (-t * if soft { 9.0 } else { 6.5 }).exp();
    let click = hn(i, 7) * (-t * 320.0).exp() * if soft { 0.08 } else { 0.25 };
    (1.7 * (body + click)).tanh()
}

fn snare(t: f32, i: usize) -> f32 {
    let tone = (TAU * 190.0 * t).sin() * (-t * 24.0).exp() * 0.5;
    let n = (hn(i, 11) + hn(i + 1, 11) + hn(i + 2, 11)) / 3.0;
    tone + n * (-t * 15.0).exp() * 0.9
}

fn clap(t: f32, i: usize) -> f32 {
    let n = hn(i, 23) - hn(i + 1, 23) * 0.6;
    let mut env = 0.0;
    for k in 0..3 {
        let tk = t - k as f32 * 0.011;
        if tk >= 0.0 {
            env += (-tk * 95.0).exp();
        }
    }
    env += (-t * 13.0).exp() * 0.45;
    n * env * 0.8
}

fn hat(t: f32, i: usize, open: bool) -> f32 {
    let n = hn(i, 31) - hn(i + 1, 31);
    n * (-t * if open { 9.0 } else { 55.0 }).exp() * 0.5
}

fn rim(t: f32, i: usize) -> f32 {
    let tone = (TAU * 820.0 * t).sin() * (-t * 60.0).exp();
    tone * 0.6 + hn(i, 41) * (-t * 90.0).exp() * 0.4
}

/// Сгенерировать трек стиля `style` длиной `secs` секунд в WAV. Возвращает темп (BPM).
pub fn render(style: &str, secs: f64, path: &Path) -> Result<f64, String> {
    let bpm = bpm_of(style);
    let beat = 60.0 / bpm;
    let total = secs.clamp(4.0, 600.0);
    let n = (total * SR as f64) as usize;
    let mut drums = Bus::new(n);
    let mut music = Bus::new(n);
    let mut kicks: Vec<f64> = Vec::new();
    let bars = (total / (beat * 4.0)).ceil() as usize + 1;

    match style {
        "phonk" => {
            // Am — F — Dm — E: тёмно, по-фонковому; ковбелл играет мотив, 808 — длинный бас с глиссандо
            let roots = [33.0f32, 29.0, 26.0, 28.0]; // A1 F1 D1 E1 (+12 ниже — 808)
            let scale = [69.0f32, 72.0, 74.0, 76.0, 79.0, 81.0]; // A минорная пентатоника вверху
            let motif: [i32; 16] = [0, -1, 2, -1, 1, -1, 3, 2, 0, -1, 2, -1, 4, 3, 1, -1];
            for bar in 0..bars {
                let b0 = bar as f64 * beat * 4.0;
                let root = roots[bar % 4];
                let intro = bar == 0;
                // бочка: 1 и «и» второй доли; хлопок на 2 и 4
                for &bt in &[0.0, 1.5, 2.75] {
                    if !intro || bt == 0.0 {
                        let at = b0 + bt * beat;
                        drums.add(at, 0.5, 0.95, 0.0, |t, i| kick(t, i, false));
                        kicks.push(at);
                    }
                }
                for &bt in &[1.0, 3.0] {
                    drums.add(b0 + bt * beat, 0.35, 0.55, 0.0, clap);
                }
                // хэты восьмыми, в конце такта — триольная дробь
                for k in 0..8 {
                    let at = b0 + k as f64 * beat / 2.0;
                    drums.add(at, 0.09, if k % 2 == 1 { 0.22 } else { 0.15 }, 0.25, |t, i| hat(t, i, false));
                }
                if bar % 2 == 1 {
                    for k in 0..6 {
                        drums.add(b0 + 3.0 * beat + k as f64 * beat / 6.0, 0.07, 0.13, -0.2, |t, i| hat(t, i, false));
                    }
                }
                // 808: длинная нота на такт с лёгким «подъездом» сверху и перегрузом
                if !intro {
                    let f = midi(root + 12.0);
                    let mut ph = 0.0f32;
                    music.add(b0, (beat * 3.6) as f32, 0.55, 0.0, move |t, _| {
                        let fr = f * (1.0 + 0.06 * (-t * 30.0).exp());
                        ph += TAU * fr / SR as f32;
                        let env = (t * 200.0).min(1.0) * (-t * 0.9).exp();
                        (2.6 * ph.sin() * env).tanh() * 0.8
                    });
                }
                // ковбелл: два «квадрата» в отношении ~1.48, быстро затухает
                for (k, &m) in motif.iter().enumerate() {
                    if m < 0 || (intro && k >= 8) {
                        continue;
                    }
                    let f = midi(scale[(m as usize + bar % 2) % scale.len()]);
                    let (mut p1, mut p2) = (0.0f32, 0.0f32);
                    let mut lp = 0.0f32;
                    music.add(b0 + k as f64 * beat / 4.0, 0.32, 0.16, if k % 2 == 0 { -0.3 } else { 0.3 }, move |t, _| {
                        p1 += TAU * f / SR as f32;
                        p2 += TAU * f * 1.48 / SR as f32;
                        let raw = square(p1, 7) + square(p2, 5) * 0.8;
                        lp += (raw - lp) * 0.35;
                        (raw - lp * 0.6) * (-t * 8.0).exp()
                    });
                }
            }
        }
        "chill" => {
            // Dm9 — G13 — Cmaj9 — Am7: тёплые аккорды «электропиано», мягкий бит, винил
            let chords: [[f32; 4]; 4] = [[62.0, 65.0, 69.0, 72.0], [59.0, 65.0, 69.0, 64.0 + 12.0], [60.0, 64.0, 67.0, 71.0], [57.0, 60.0, 64.0, 67.0]];
            let roots = [38.0f32, 43.0, 36.0, 45.0];
            for bar in 0..bars {
                let b0 = bar as f64 * beat * 4.0;
                let sw = beat * 0.08; // свинг
                for &bt in &[0.0, 2.5] {
                    let at = b0 + bt * beat;
                    drums.add(at, 0.45, 0.8, 0.0, |t, i| kick(t, i, true));
                    kicks.push(at);
                }
                for &bt in &[1.0, 3.0] {
                    drums.add(b0 + bt * beat, 0.25, 0.42, 0.05, |t, i| snare(t, i) * 0.6 + rim(t, i) * 0.4);
                }
                for k in 0..8 {
                    let at = b0 + k as f64 * beat / 2.0 + if k % 2 == 1 { sw } else { 0.0 };
                    drums.add(at, 0.06, if k % 2 == 1 { 0.09 } else { 0.13 }, 0.3, |t, i| hat(t, i, false));
                }
                let ch = chords[bar % 4];
                for (j, &m) in ch.iter().enumerate() {
                    let f = midi(m);
                    let mut ph = 0.0f32;
                    music.add(b0 + j as f64 * 0.012, (beat * 3.9) as f32, 0.085, (j as f32 - 1.5) * 0.25, move |t, _| {
                        ph += TAU * f / SR as f32;
                        let trem = 1.0 + 0.12 * (TAU * 4.5 * t).sin();
                        let env = (t * 120.0).min(1.0) * (-t * 0.7).exp();
                        (ph.sin() + (ph * 2.0).sin() * 0.25 + (ph * 3.0).sin() * 0.08) * env * trem
                    });
                }
                let f = midi(roots[bar % 4]);
                for &bt in &[0.0, 2.5] {
                    let mut ph = 0.0f32;
                    music.add(b0 + bt * beat, (beat * 1.4) as f32, 0.32, 0.0, move |t, _| {
                        ph += TAU * f / SR as f32;
                        (ph.sin() + (ph * 2.0).sin() * 0.2) * (t * 150.0).min(1.0) * (-t * 2.2).exp()
                    });
                }
            }
            // винил: редкие щелчки и тихое шипение
            let hiss = 0.006f32;
            music.add(0.0, total as f32, 1.0, 0.0, move |_, i| {
                let crack = if hn(i, 97) > 0.9993 { hn(i, 5) * 0.25 } else { 0.0 };
                (hn(i, 3) - hn(i + 1, 3)) * hiss + crack
            });
        }
        _ => {
            // «драйв»: Am — F — C — G, бочка на каждую долю, бас на слабые восьмые с «качанием»
            let chords: [[f32; 3]; 4] = [[57.0, 60.0, 64.0], [57.0, 60.0, 65.0], [55.0, 60.0, 64.0], [55.0, 59.0, 62.0]];
            let roots = [45.0f32, 41.0, 48.0, 43.0];
            for bar in 0..bars {
                let b0 = bar as f64 * beat * 4.0;
                let intro = bar == 0;
                for k in 0..4 {
                    let at = b0 + k as f64 * beat;
                    if !intro || k == 0 {
                        drums.add(at, 0.45, 0.95, 0.0, |t, i| kick(t, i, false));
                        kicks.push(at);
                    }
                }
                for &bt in &[1.0, 3.0] {
                    drums.add(b0 + bt * beat, 0.35, 0.5, 0.0, |t, i| clap(t, i) * 0.8 + snare(t, i) * 0.3);
                }
                for k in 0..16 {
                    let at = b0 + k as f64 * beat / 4.0;
                    let open = k % 4 == 2;
                    let v = if open { 0.2 } else if k % 2 == 1 { 0.08 } else { 0.12 };
                    drums.add(at, if open { 0.3 } else { 0.07 }, v, 0.3, move |t, i| hat(t, i, open));
                }
                let ch = chords[bar % 4];
                // аккорды: мягкая «пила» с медленной атакой
                for (j, &m) in ch.iter().enumerate() {
                    for det in [-0.07f32, 0.07] {
                        let f = midi(m + det);
                        let mut ph = 0.0f32;
                        music.add(b0, (beat * 4.0) as f32, 0.055, det * 6.0, move |t, _| {
                            ph += TAU * f / SR as f32;
                            let env = (t * 6.0).min(1.0) * (1.0 - (t / (beat as f32 * 4.0)).powi(4));
                            saw(ph, 6) * env
                        });
                    }
                    let _ = j;
                }
                // бас на «и» каждой доли
                if !intro {
                    let f = midi(roots[bar % 4]);
                    for k in 0..4 {
                        let mut ph = 0.0f32;
                        let mut lp = 0.0f32;
                        music.add(b0 + (k as f64 + 0.5) * beat, (beat * 0.45) as f32, 0.42, 0.0, move |t, _| {
                            ph += TAU * f / SR as f32;
                            let raw = saw(ph, 8);
                            lp += (raw - lp) * 0.18;
                            lp * (t * 300.0).min(1.0) * (-t * 4.0).exp() * 1.6
                        });
                    }
                }
                // арпеджио шестнадцатыми со второго такта
                if bar >= 1 {
                    let pat = [0usize, 1, 2, 1];
                    for k in 0..16 {
                        let f = midi(ch[pat[k % 4]] + 12.0);
                        let mut ph = 0.0f32;
                        music.add(b0 + k as f64 * beat / 4.0, 0.2, 0.07, if k % 2 == 0 { -0.35 } else { 0.35 }, move |t, _| {
                            ph += TAU * f / SR as f32;
                            square(ph, 5) * (-t * 14.0).exp()
                        });
                    }
                }
            }
        }
    }

    // «качание»: музыка приседает под каждую бочку (как в настоящих треках)
    let depth = if style == "chill" { 0.25f32 } else { 0.55 };
    let mut ki = 0usize;
    let mut last_k = -10.0f64;
    let fade_from = (total - 2.0).max(0.0);
    let mut out: Vec<i16> = Vec::with_capacity(n * 2);
    let mut peak = 0.0f32;
    let mut mix_l = vec![0f32; n];
    let mut mix_r = vec![0f32; n];
    for i in 0..n {
        let t = i as f64 / SR as f64;
        while ki < kicks.len() && kicks[ki] <= t {
            last_k = kicks[ki];
            ki += 1;
        }
        let duck = 1.0 - depth * (-((t - last_k) as f32) * 9.0).exp();
        let fade = if t > fade_from { (1.0 - (t - fade_from) / 2.0).max(0.0) as f32 } else { 1.0 };
        let l = ((drums.l[i] + music.l[i] * duck) * 1.1).tanh() * fade;
        let r = ((drums.r[i] + music.r[i] * duck) * 1.1).tanh() * fade;
        peak = peak.max(l.abs()).max(r.abs());
        mix_l[i] = l;
        mix_r[i] = r;
    }
    let g = if peak > 0.0 { 0.89 / peak } else { 1.0 };
    for i in 0..n {
        out.push((mix_l[i] * g * 32767.0) as i16);
        out.push((mix_r[i] * g * 32767.0) as i16);
    }
    write_wav(path, &out, 2, SR as u32)?;
    Ok(bpm)
}

/// WAV 16 бит.
pub fn write_wav(path: &Path, samples: &[i16], ch: u16, rate: u32) -> Result<(), String> {
    std::fs::write(path, wav_bytes(samples, ch, rate)).map_err(|e| e.to_string())
}

pub fn wav_bytes(samples: &[i16], ch: u16, rate: u32) -> Vec<u8> {
    let data = (samples.len() * 2) as u32;
    let mut v = Vec::with_capacity(44 + data as usize);
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&(36 + data).to_le_bytes());
    v.extend_from_slice(b"WAVEfmt ");
    v.extend_from_slice(&16u32.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&ch.to_le_bytes());
    v.extend_from_slice(&rate.to_le_bytes());
    v.extend_from_slice(&(rate * ch as u32 * 2).to_le_bytes());
    v.extend_from_slice(&(ch * 2).to_le_bytes());
    v.extend_from_slice(&16u16.to_le_bytes());
    v.extend_from_slice(b"data");
    v.extend_from_slice(&data.to_le_bytes());
    for s in samples {
        v.extend_from_slice(&s.to_le_bytes());
    }
    v
}

/// Темп и первая доля трека пользователя по громкости (моно, `rate` Гц): (BPM, секунда первой доли).
pub fn detect_beat(pcm: &[i16], rate: u32) -> Option<(f64, f64)> {
    let hop = (rate / 100) as usize; // 10 мс
    if hop == 0 || pcm.len() < hop * 400 {
        return None;
    }
    let mut env: Vec<f32> = pcm
        .chunks(hop)
        .map(|c| (c.iter().map(|s| (*s as f32 / 32768.0).powi(2)).sum::<f32>() / c.len() as f32 + 1e-7).ln())
        .collect();
    // «атаки»: рост громкости
    let mut on = vec![0f32; env.len()];
    for i in 1..env.len() {
        on[i] = (env[i] - env[i - 1]).max(0.0);
    }
    env.clear();
    let mean = on.iter().sum::<f32>() / on.len() as f32;
    for v in on.iter_mut() {
        *v = (*v - mean).max(0.0);
    }
    let (mut best, mut best_lag) = (0f32, 0usize);
    // 70–180 BPM → период 33–86 шагов по 10 мс
    for lag in 33..=86usize {
        let mut s = 0f32;
        for i in lag..on.len() {
            s += on[i] * on[i - lag];
        }
        // небольшое предпочтение темпам около 120
        let bpm = 6000.0 / lag as f32;
        let w = 1.0 - ((bpm - 120.0) / 120.0).abs() * 0.3;
        if s * w > best {
            best = s * w;
            best_lag = lag;
        }
    }
    if best_lag == 0 {
        return None;
    }
    let (mut bp, mut bphase) = (0f32, 0usize);
    for ph in 0..best_lag {
        let mut s = 0f32;
        let mut i = ph;
        while i < on.len() {
            s += on[i];
            i += best_lag;
        }
        if s > bp {
            bp = s;
            bphase = ph;
        }
    }
    Some((6000.0 / best_lag as f64, bphase as f64 / 100.0))
}
