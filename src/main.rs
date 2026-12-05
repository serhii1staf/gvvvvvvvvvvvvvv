#![allow(dead_code)]
// ==============================================================
//  АВТОКЛИКЕР · Rust + Win32
//  Без Electron. Без браузера. Без единого внешнего крейта.
//  Сборка:  rustc --edition 2021 -O auto_clicker.rs
// ==============================================================

use std::io::{self, Write};
use std::time::{Duration, Instant};

// ---------- Win32: объявляем сами, чтобы не тянуть крейты ----------

#[repr(C)]
#[derive(Clone, Copy)]
struct MOUSEINPUT {
    dx: i32,
    dy: i32,
    mouse_data: u32,
    flags: u32,
    time: u32,
    extra_info: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct KEYBDINPUT {
    vk: u16,
    scan: u16,
    flags: u32,
    time: u32,
    extra_info: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct HARDWAREINPUT {
    msg: u32,
    param_l: u16,
    param_h: u16,
}

#[repr(C)]
#[derive(Clone, Copy)]
union RawInput {
    mouse: MOUSEINPUT,
    key: KEYBDINPUT,
    hw: HARDWAREINPUT,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct INPUT {
    kind: u32,
    data: RawInput,
}

// user32 и winmm грузим в рантайме: сборка не зависит от набора файлов импорта
// в тулчейне. Внешняя библиотека одна - kernel32, она есть в любой Windows.
#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryA(name: *const u8) -> usize;
    fn GetProcAddress(module: usize, name: *const u8) -> usize;
}

type SendInputFn = extern "system" fn(u32, *mut INPUT, i32) -> u32;
type GetKeyFn = extern "system" fn(i32) -> i16;

struct User32 {
    send_input: SendInputFn,
    get_key: GetKeyFn,
}

static USER32: std::sync::OnceLock<User32> = std::sync::OnceLock::new();

fn user32() -> &'static User32 {
    USER32.get_or_init(|| unsafe {
        let module = LoadLibraryA(b"user32.dll\0".as_ptr());
        let send = GetProcAddress(module, b"SendInput\0".as_ptr());
        let key = GetProcAddress(module, b"GetAsyncKeyState\0".as_ptr());
        if module == 0 || send == 0 || key == 0 {
            eprintln!("  ! Не удалось получить user32.dll");
            std::process::exit(1);
        }
        User32 {
            send_input: std::mem::transmute(send),
            get_key: std::mem::transmute(key),
        }
    })
}

const INPUT_MOUSE: u32 = 0;
const MOUSEEVENTF_LEFTDOWN: u32 = 0x0002;
const MOUSEEVENTF_LEFTUP: u32 = 0x0004;
const VK_ESCAPE: i32 = 0x1B;

// (название, virtual-key код)
const KEYS: [(&str, i32); 12] = [
    ("F6", 0x75),
    ("F5", 0x74),
    ("F7", 0x76),
    ("F8", 0x77),
    ("F9", 0x78),
    ("F10", 0x79),
    ("Левый Ctrl", 0xA2),
    ("Правый Ctrl", 0xA3),
    ("Левый Alt", 0xA4),
    ("Правый Alt", 0xA5),
    ("Пробел", 0x20),
    ("Кнопка мыши 5", 0x06),
];

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Clicks, // нажать + отпустить каждые N мс
    Hold,   // держать ЛКМ нажатой, пока активно
}

impl Mode {
    fn title(&self) -> &'static str {
        match self {
            Mode::Clicks => "клики (нажатие + отпускание)",
            Mode::Hold => "удержание ЛКМ",
        }
    }
}

struct Config {
    interval: u64,
    key: usize,
    mode: Mode,
}

type PeriodFn = extern "system" fn(u32) -> u32;

// Точность таймера Windows: 15.6 мс -> 1 мс. Грузим winmm в рантайме,
// чтобы не зависеть от наличия файла импорта в тулчейне.
fn enable_fast_timer() -> bool {
    unsafe {
        let module = LoadLibraryA(b"winmm.dll\0".as_ptr());
        if module == 0 {
            return false;
        }
        let addr = GetProcAddress(module, b"timeBeginPeriod\0".as_ptr());
        if addr == 0 {
            return false;
        }
        let begin: PeriodFn = std::mem::transmute(addr);
        begin(1) == 0
    }
}

fn key_down(vk: i32) -> bool {
    ((user32().get_key)(vk) as u16 & 0x8000) != 0
}

fn mouse_input(flags: u32) -> INPUT {
    INPUT {
        kind: INPUT_MOUSE,
        data: RawInput {
            mouse: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouse_data: 0,
                flags,
                time: 0,
                extra_info: 0,
            },
        },
    }
}

fn push(inputs: &mut [INPUT]) {
    (user32().send_input)(
        inputs.len() as u32,
        inputs.as_mut_ptr(),
        std::mem::size_of::<INPUT>() as i32,
    );
}

fn click_once() {
    let mut buf = [mouse_input(MOUSEEVENTF_LEFTDOWN), mouse_input(MOUSEEVENTF_LEFTUP)];
    push(&mut buf);
}

fn left_down() {
    let mut buf = [mouse_input(MOUSEEVENTF_LEFTDOWN)];
    push(&mut buf);
}

fn left_up() {
    let mut buf = [mouse_input(MOUSEEVENTF_LEFTUP)];
    push(&mut buf);
}

// Точное ожидание до АБСОЛЮТНОГО момента target.
// fast = true  -> спим короткими кусками и доспиниваем spin-loop'ом.
// Возвращает false, если пора останавливаться (ESC / отпустили клавишу / конец проверки).
fn wait_until(target: Instant, vk: i32, fast: bool, watch_key: bool, stop_at: Option<Instant>) -> bool {
    let mut last_poll = Instant::now();
    loop {
        if last_poll.elapsed() >= Duration::from_millis(2) {
            if key_down(VK_ESCAPE) || (watch_key && !key_down(vk)) {
                return false;
            }
            if let Some(t) = stop_at {
                if Instant::now() >= t {
                    return false;
                }
            }
            last_poll = Instant::now();
        }

        let now = Instant::now();
        if now >= target {
            return true;
        }

        let left = target - now;
        if fast {
            if left > Duration::from_millis(3) {
                std::thread::sleep(left - Duration::from_millis(1));
            } else {
                std::hint::spin_loop();
            }
        } else if left > Duration::from_millis(60) {
            std::thread::sleep(left - Duration::from_millis(25));
        } else {
            std::hint::spin_loop();
        }
    }
}

fn draw_clicks(count: u64, interval: u64, elapsed: Duration) {
    let secs = elapsed.as_secs_f64();
    let rate = if secs > 0.0 { count as f64 / secs } else { 0.0 };
    print!(
        "\r    Клики: {:<9} Интервал: {:<5} мс   {:>8.1} кликов/с   ESC - стоп    ",
        count, interval, rate
    );
    let _ = io::stdout().flush();
}

fn draw_hold(elapsed: Duration) {
    print!(
        "\r    ЛКМ зажата: {:>6.1} с                            ESC - стоп    ",
        elapsed.as_secs_f64()
    );
    let _ = io::stdout().flush();
}

fn run(cfg: &Config, fast: bool, limit: Option<Duration>) {
    let (label, vk) = KEYS[cfg.key];
    let interval = Duration::from_millis(cfg.interval.max(1));

    println!();
    match limit {
        Some(d) => println!("  ПРОВЕРКА: работаю {} секунд. ESC - стоп.", d.as_secs()),
        None if cfg.mode == Mode::Hold => {
            println!("  Удерживайте '{}' - ЛКМ будет зажата. ESC - стоп.", label)
        }
        None => println!(
            "  Удерживайте '{}' - клик каждые {} мс. ESC - стоп.",
            label, cfg.interval
        ),
    }
    println!();

    let t0 = Instant::now();
    let stop_at = limit.map(|d| t0 + d);
    let mut count: u64 = 0;
    let mut last_draw = Instant::now();

    if cfg.mode == Mode::Hold {
        left_down();
        loop {
            if key_down(VK_ESCAPE) {
                break;
            }
            if stop_at.is_none() && !key_down(vk) {
                break;
            }
            if let Some(t) = stop_at {
                if Instant::now() >= t {
                    break;
                }
            }
            if last_draw.elapsed() >= Duration::from_millis(100) {
                draw_hold(t0.elapsed());
                last_draw = Instant::now();
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        left_up();
        println!();
        println!("  ЛКМ отпущена.");
        return;
    }

    let watch_key = limit.is_none();
    let mut next = Instant::now();

    loop {
        if watch_key && !key_down(vk) {
            break;
        }
        if let Some(t) = stop_at {
            if Instant::now() >= t {
                break;
            }
        }

        click_once();
        count += 1;

        if last_draw.elapsed() >= Duration::from_millis(120) {
            draw_clicks(count, cfg.interval, t0.elapsed());
            last_draw = Instant::now();
        }

        // планируем следующий клик от АБСОЛЮТНОГО момента, а не "спим + интервал"
        next += interval;
        let now = Instant::now();
        if next < now {
            next = now; // если отстаём - не копим долг
        }
        if !wait_until(next, vk, fast, watch_key, stop_at) {
            break;
        }
    }

    println!();
    if key_down(VK_ESCAPE) {
        println!("  Остановлено по ESC.");
    } else if limit.is_some() {
        println!("  Проверка завершена. Кликов: {}.", count);
    } else {
        println!("  Клавиша '{}' отпущена. Кликов: {}.", KEYS[cfg.key].0, count);
    }
}

fn ask(prompt: &str) -> String {
    print!("{}", prompt);
    let _ = io::stdout().flush();
    let mut line = String::new();
    if io::stdin().read_line(&mut line).is_err() {
        return String::new();
    }
    line.trim().to_string()
}

fn menu(cfg: &Config) {
    println!("--------------------------------------------------------");
    println!("  ТЕКУЩИЕ НАСТРОЙКИ");
    println!("    Интервал : {} мс", cfg.interval);
    println!("    Клавиша  : {} (удерживать)", KEYS[cfg.key].0);
    println!("    Режим    : {}", cfg.mode.title());
    println!("--------------------------------------------------------");
    println!("  [1] Интервал         1 - 5000 мс");
    println!("  [2] Горячая клавиша");
    println!("  [3] Режим            клики / удержание ЛКМ");
    println!("  [4] Проверка         5 секунд, без клавиши");
    println!("  [5] ЗАПУСК");
    println!("  [0] Выход");
    println!("--------------------------------------------------------");
}

fn main() {
    let fast = enable_fast_timer();
    let mut cfg = Config {
        interval: 50,
        key: 0,
        mode: Mode::Clicks,
    };

    println!("========================================================");
    println!("   АВТОКЛИКЕР  ·  Rust + Win32  ·  без зависимостей");
    println!("========================================================");
    if fast {
        println!("   Таймер: timeBeginPeriod(1) - точность 1 мс");
    } else {
        println!("   Таймер: системный - точность ниже, интервалы до ~60 мс крутятся");
    }
    println!();

    loop {
        menu(&cfg);
        match ask("  > ").as_str() {
            "1" => {
                println!("  Интервал в миллисекундах (1-5000):");
                match ask("  > ").parse::<u64>() {
                    Ok(v) if (1..=5000).contains(&v) => cfg.interval = v,
                    Ok(_) => println!("  ! Нужно число от 1 до 5000"),
                    Err(_) => println!("  ! Это не число"),
                }
            }
            "2" => {
                println!("  Выбери горячую клавишу:");
                for (i, k) in KEYS.iter().enumerate() {
                    print!("    [{:>2}] {:<16}", i + 1, k.0);
                    if (i + 1) % 3 == 0 {
                        println!();
                    }
                }
                println!();
                match ask("  > ").parse::<usize>() {
                    Ok(n) if n >= 1 && n <= KEYS.len() => cfg.key = n - 1,
                    _ => println!("  ! Неверный номер"),
                }
            }
            "3" => {
                cfg.mode = match cfg.mode {
                    Mode::Clicks => Mode::Hold,
                    Mode::Hold => Mode::Clicks,
                };
            }
            "4" => run(&cfg, fast, Some(Duration::from_secs(5))),
            "5" => run(&cfg, fast, None),
            "0" => break,
            _ => println!("  ! Нет такого пункта"),
        }
        println!();
    }

    println!("Выход. Пока!");
}
