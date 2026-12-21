//! Голосовой ввод для чата ИИ: кнопка с микрофоном → программа записывает голос (16 кГц, моно),
//! сама останавливается, когда ты замолчал, и переводит речь в текст бесплатной нейросетью Whisper
//! (OVHcloud, без ключа; любой язык). Текст сразу уходит ИИ, как будто ты его напечатал.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows_sys::Win32::Media::Audio::*;

/// 0 — ничего, 1 — слушаю, 2 — распознаю
pub static STATE: AtomicU8 = AtomicU8::new(0);
/// громкость голоса сейчас, 0..100 (для «волны» на кнопке)
pub static LEVEL: AtomicU32 = AtomicU32::new(0);
static STOP: AtomicBool = AtomicBool::new(false);
static RESULT: Mutex<Option<Result<String, String>>> = Mutex::new(None);
/// когда начали слушать (для таймера на кнопке)
pub static STARTED: Mutex<Option<Instant>> = Mutex::new(None);

/// что отвечал сервер на каждую попытку (для проверки в CI)
pub static DIAG: Mutex<String> = Mutex::new(String::new());

const RATE: u32 = 16_000;
const MAX_SECS: u64 = 55;

pub fn listening() -> bool {
    STATE.load(Relaxed) == 1
}
pub fn busy() -> bool {
    STATE.load(Relaxed) != 0
}

/// Распознанный текст (один раз).
pub fn take() -> Option<Result<String, String>> {
    RESULT.lock().ok().and_then(|mut r| r.take())
}

fn done(r: Result<String, String>) {
    if let Ok(mut g) = RESULT.lock() {
        *g = Some(r);
    }
    STATE.store(0, Relaxed);
    LEVEL.store(0, Relaxed);
    crate::ai::notify();
}

/// Нажали на микрофон: начать слушать или закончить (и распознать).
pub fn toggle() {
    match STATE.load(Relaxed) {
        1 => STOP.store(true, Relaxed),
        2 => {}
        _ => {
            STOP.store(false, Relaxed);
            STATE.store(1, Relaxed);
            if let Ok(mut s) = STARTED.lock() {
                *s = Some(Instant::now());
            }
            let _ = std::thread::Builder::new().name("voice".into()).spawn(|| match record() {
                Ok(pcm) => {
                    STATE.store(2, Relaxed);
                    crate::ai::notify();
                    let wav = crate::music::wav_bytes(&pcm, 1, RATE);
                    done(transcribe(&wav));
                }
                Err(e) => done(Err(e)),
            });
        }
    }
}

/// Запись с микрофона по умолчанию, пока не нажмут ещё раз / не замолчат на 1,6 с после речи / 55 с.
fn record() -> Result<Vec<i16>, String> {
    unsafe {
        let fmt = WAVEFORMATEX {
            wFormatTag: 1, // PCM
            nChannels: 1,
            nSamplesPerSec: RATE,
            nAvgBytesPerSec: RATE * 2,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let mut h: HWAVEIN = std::mem::zeroed();
        let r = waveInOpen(&mut h, u32::MAX /* WAVE_MAPPER */, &fmt, 0, 0, 0 /* CALLBACK_NULL */);
        if r != 0 {
            return Err(if r == 2 || r == 6 {
                "не нашёл микрофон — подключи его или разреши доступ: Параметры Windows → Конфиденциальность → Микрофон".into()
            } else {
                format!("микрофон не открылся (код {r}) — проверь, что он подключён и разрешён в параметрах Windows")
            });
        }
        // 6 буферов по 100 мс
        const N: usize = 6;
        let per = (RATE / 10) as usize;
        let mut bufs: Vec<Vec<i16>> = (0..N).map(|_| vec![0i16; per]).collect();
        let mut hdrs: Vec<WAVEHDR> = (0..N).map(|_| std::mem::zeroed()).collect();
        let sz = std::mem::size_of::<WAVEHDR>() as u32;
        for k in 0..N {
            hdrs[k].lpData = bufs[k].as_mut_ptr() as *mut u8;
            hdrs[k].dwBufferLength = (per * 2) as u32;
            waveInPrepareHeader(h, &mut hdrs[k], sz);
            waveInAddBuffer(h, &mut hdrs[k], sz);
        }
        waveInStart(h);
        let t0 = Instant::now();
        let mut out: Vec<i16> = Vec::new();
        let mut spoke = false;
        let mut quiet_since: Option<Instant> = None;
        let mut noise = 0f32; // уровень тишины (подстраивается)
        let mut next = 0usize;
        loop {
            if STOP.load(Relaxed) || t0.elapsed().as_secs() >= MAX_SECS {
                break;
            }
            let hd = &mut hdrs[next];
            if std::ptr::addr_of!(hd.dwFlags).read_unaligned() & 1 /* WHDR_DONE */ == 0 {
                std::thread::sleep(Duration::from_millis(15));
                continue;
            }
            let n = (hd.dwBytesRecorded / 2) as usize;
            let chunk = &bufs[next][..n.min(per)];
            out.extend_from_slice(chunk);
            let rms = (chunk.iter().map(|s| (*s as f32).powi(2)).sum::<f32>() / chunk.len().max(1) as f32).sqrt();
            if noise == 0.0 {
                noise = rms.clamp(80.0, 600.0);
            }
            let loud = rms > (noise * 3.0).max(500.0);
            if !loud {
                noise = noise * 0.95 + rms.max(60.0) * 0.05;
            }
            LEVEL.store(((rms / 60.0).min(100.0)) as u32, Relaxed);
            if loud {
                spoke = true;
                quiet_since = None;
            } else if spoke {
                let q = *quiet_since.get_or_insert_with(Instant::now);
                if q.elapsed() >= Duration::from_millis(1600) {
                    break;
                }
            }
            // ничего не сказал за 8 с — выключаемся
            if !spoke && t0.elapsed().as_secs() >= 8 {
                waveInReset(h);
                for k in 0..N {
                    waveInUnprepareHeader(h, &mut hdrs[k], sz);
                }
                waveInClose(h);
                return Err("не услышал голос — проверь микрофон (Параметры Windows → Звук → Ввод) и говори чуть громче".into());
            }
            hd.dwFlags &= !1;
            hd.dwBytesRecorded = 0;
            waveInAddBuffer(h, hd, sz);
            // «волна» на кнопке — 5 раз в секунду (чаще окно перерисовывать незачем)
            if next % 2 == 0 {
                crate::ai::notify();
            }
            next = (next + 1) % N;
        }
        waveInReset(h);
        for k in 0..N {
            waveInUnprepareHeader(h, &mut hdrs[k], sz);
        }
        waveInClose(h);
        drop(bufs);
        if out.len() < (RATE / 2) as usize {
            return Err("слишком коротко — нажми микрофон и скажи фразу".into());
        }
        Ok(out)
    }
}

/// Речь → текст: Whisper на OVHcloud без ключа (2 запроса в минуту на модель — моделей две).
pub fn transcribe(wav: &[u8]) -> Result<String, String> {
    let mut last = String::new();
    let mut log: Vec<String> = Vec::new();
    // общий адрес и «свой» адрес каждой модели — лимиты у них свои; при «занято» ждём чуть дольше
    const OAI: &str = "https://oai.endpoints.kepler.ai.cloud.ovh.net/v1/audio/transcriptions";
    const V3: &str = "https://whisper-large-v3.endpoints.kepler.ai.cloud.ovh.net/api/openai_compat/v1/audio/transcriptions";
    const TURBO: &str = "https://whisper-large-v3-turbo.endpoints.kepler.ai.cloud.ovh.net/api/openai_compat/v1/audio/transcriptions";
    let plan: [(&str, &str, u64); 7] = [
        (OAI, "whisper-large-v3-turbo", 0),
        (OAI, "whisper-large-v3", 200),
        (TURBO, "whisper-large-v3-turbo", 200),
        (V3, "whisper-large-v3", 200),
        (OAI, "whisper-large-v3-turbo", 4000),
        (TURBO, "whisper-large-v3-turbo", 1000),
        (OAI, "whisper-large-v3", 6000),
    ];
    for (url, model, pause) in plan {
        std::thread::sleep(Duration::from_millis(pause));
        let host: String = url[8..].chars().take_while(|c| *c != '.').collect();
        let b = "----AutoClickerVoice7MA4YWxkTrZu0gW";
        let mut body: Vec<u8> = Vec::with_capacity(wav.len() + 600);
        let field = |body: &mut Vec<u8>, name: &str, val: &str| {
            body.extend_from_slice(format!("--{b}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{val}\r\n").as_bytes());
        };
        field(&mut body, "model", model);
        field(&mut body, "temperature", "0");
        field(&mut body, "response_format", "json");
        body.extend_from_slice(
            format!("--{b}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"voice.wav\"\r\nContent-Type: audio/wav\r\n\r\n").as_bytes(),
        );
        body.extend_from_slice(wav);
        body.extend_from_slice(format!("\r\n--{b}--\r\n").as_bytes());
        let headers = [format!("Content-Type: multipart/form-data; boundary={b}")];
        let r = crate::net::request("POST", url, &headers, Some(&body[..]), 45_000);
        let snip = |resp: &[u8]| String::from_utf8_lossy(resp).chars().take(160).collect::<String>().replace('\n', " ");
        match r {
            Some((200, resp)) => {
                let v: serde_json::Value = serde_json::from_slice(&resp).unwrap_or_default();
                let t = v.get("text").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
                if t.is_empty() {
                    return Err("не разобрал слова — скажи ещё раз чуть чётче".into());
                }
                return Ok(t);
            }
            Some((429, resp)) => {
                log.push(format!("{host}/{model}: 429 {}", snip(&resp)));
                last = "сервер распознавания занят (лимит в минуту)".into();
            }
            Some((code, resp)) => {
                log.push(format!("{host}/{model}: {code} {}", snip(&resp)));
                last = format!("сервер распознавания ответил {code}: {}", snip(&resp));
            }
            None => {
                log.push(format!("{host}/{model}: нет связи"));
                last = "нет связи с сервером распознавания".into();
            }
        }
        if let Ok(mut d) = DIAG.lock() {
            *d = log.join(" | ");
        }
    }
    Err(format!("{last}. Можно говорить через голосовой ввод Windows: Win+H в поле чата."))
}

/// Проверка в CI: `--voice-test файл.wav out.txt` — распознать готовую запись.
pub fn self_test(wav: &str, out: &str) {
    let r = std::fs::read(wav).map_err(|e| e.to_string()).and_then(|d| transcribe(&d));
    let _ = std::fs::write(out, match r {
        Ok(t) => format!("OK {t}"),
        Err(e) => format!("ERR {e} :: {}", DIAG.lock().map(|d| d.clone()).unwrap_or_default()),
    });
}
